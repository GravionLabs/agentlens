#!/usr/bin/env node
// The ready mark of an issue (#1370): the label `ready` plus one marker comment `<!-- ready: sha256=<hash> -->`
// with the SHA-256 of the issue body. `node ready-mark.mts hash|set|verify <nr> [--repo <owner/name>]`.
// `hash` prints the hash; `set` writes the mark after `planner refine` accepted the issue; `verify` is a gate
// (result contract of `deliver/scripts/gates/result.mts`): `pass` only when the label is there and the marker
// of a person with write access holds the hash of the current body.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { type GateResult, UsageError, gateMain } from '../../deliver/scripts/gates/result.mts';

const USAGE = 'usage: ready-mark.mts hash|set|verify <nr> [--repo <owner/name>]';
export const READY = 'ready';
export const HOLD_LABELS = ['needs-refinement', 'needs-decision'];
const MARKER = /^<!-- ready: sha256=([0-9a-f]{64}) -->/;
// only these may write a mark that counts: the owner, a member or a collaborator
const TRUSTED = new Set(['OWNER', 'MEMBER', 'COLLABORATOR']);

export type Comment = { id: number; body: string; authorAssociation: string };
export type IssueState = { body: string; labels: string[]; comments: Comment[] };

/** The tracker calls the mark needs; the default is `gh`, a test passes a fake. */
export interface MarkPort {
  issue(nr: number): IssueState;
  addLabel(nr: number, label: string): void;
  removeLabel(nr: number, label: string): void;
  postComment(nr: number, body: string): void;
  editComment(id: number, body: string): void;
}

/** SHA-256 (hex) of the body; line endings are normalized because the tracker may store CRLF. */
export function bodyHash(body: string): string {
  return createHash('sha256').update(body.replace(/\r\n/g, '\n'), 'utf8').digest('hex');
}

export const markerOf = (hash: string): string => `<!-- ready: sha256=${hash} -->`;

/** The marker comment text: the marker, then one readable line. */
export function markComment(hash: string, date: string): string {
  return `${markerOf(hash)}\nReady: checked on ${date}, accepted by the owner.`;
}

const markers = (comments: Comment[]) =>
  comments.filter((c) => TRUSTED.has(c.authorAssociation) && MARKER.test(c.body));

/** `pass` when the label is present and the last marker of a trusted author holds the hash of the current body. */
export function verifyMark(port: MarkPort, nr: number): GateResult {
  const evidence: Record<string, unknown> = { issue: nr };
  const state = port.issue(nr);
  const hash = bodyHash(state.body);
  evidence.hash = hash;
  if (!state.labels.some((l) => l.toLowerCase() === READY))
    return { result: 'fail', reason: `#${nr} has no label ${READY}`, evidence };
  const last = markers(state.comments).at(-1);
  if (!last) return { result: 'fail', reason: `#${nr} has no ready marker comment`, evidence };
  const recorded = MARKER.exec(last.body)![1]!;
  evidence.recorded = recorded;
  if (recorded !== hash)
    return { result: 'fail', reason: `#${nr} was edited after it was accepted`, evidence };
  return { result: 'pass', reason: `#${nr} is ready for the recorded text`, evidence };
}

/**
 * Sets the mark for the body as it stands: label `ready`, the hold labels removed, one marker comment (an existing
 * one is edited, an identical one is left alone). Returns what it changed.
 */
export function setMark(port: MarkPort, nr: number, date: string): GateResult {
  const state = port.issue(nr);
  const hash = bodyHash(state.body);
  const changed: string[] = [];
  if (!state.labels.some((l) => l.toLowerCase() === READY)) {
    port.addLabel(nr, READY);
    changed.push('label');
  }
  for (const hold of HOLD_LABELS) {
    if (state.labels.some((l) => l.toLowerCase() === hold)) {
      port.removeLabel(nr, hold);
      changed.push(`-${hold}`);
    }
  }
  const [first] = markers(state.comments);
  if (!first) {
    port.postComment(nr, markComment(hash, date));
    changed.push('comment');
  } else if (MARKER.exec(first.body)![1] !== hash) {
    port.editComment(first.id, markComment(hash, date));
    changed.push('comment-updated');
  }
  return {
    result: 'pass',
    reason: changed.length ? `#${nr} marked ready` : `#${nr} already marked ready`,
    evidence: { issue: nr, hash, changed },
  };
}

/** `gh`-backed port of a repository. */
export function ghPort(repo: string): MarkPort {
  const gh = (...args: string[]) =>
    execFileSync('gh', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  return {
    issue(nr) {
      const view = JSON.parse(
        gh('issue', 'view', String(nr), '--repo', repo, '--json', 'body,labels'),
      ) as { body: string; labels: { name: string }[] };
      const out = gh(
        'api',
        '--paginate',
        `repos/${repo}/issues/${nr}/comments?per_page=100`,
        '--jq',
        '.[]|{id,body,authorAssociation:.author_association}',
      );
      const comments = out
        .split('\n')
        .filter(Boolean)
        .map((line) => JSON.parse(line) as Comment);
      return { body: view.body ?? '', labels: view.labels.map((l) => l.name), comments };
    },
    addLabel: (nr, label) =>
      void gh('issue', 'edit', String(nr), '--repo', repo, '--add-label', label),
    removeLabel: (nr, label) =>
      void gh('issue', 'edit', String(nr), '--repo', repo, '--remove-label', label),
    postComment: (nr, body) =>
      void gh('api', '-X', 'POST', `repos/${repo}/issues/${nr}/comments`, '-f', `body=${body}`),
    editComment: (id, body) =>
      void gh('api', '-X', 'PATCH', `repos/${repo}/issues/comments/${id}`, '-f', `body=${body}`),
  };
}

async function main(args: string[]): Promise<GateResult> {
  const { values, positionals } = parseArgs({
    args,
    allowPositionals: true,
    options: { repo: { type: 'string' } },
  });
  const [command, number, ...rest] = positionals;
  if (
    !['hash', 'set', 'verify'].includes(command ?? '') ||
    !/^[1-9]\d*$/.test(number ?? '') ||
    rest.length
  )
    throw new UsageError(USAGE);
  const repo =
    values.repo ??
    execFileSync('gh', ['repo', 'view', '--json', 'nameWithOwner', '-q', '.nameWithOwner'], {
      encoding: 'utf8',
    }).trim();
  const port = ghPort(repo);
  const nr = Number(number);
  try {
    if (command === 'hash') {
      const hash = bodyHash(port.issue(nr).body);
      return { result: 'pass', reason: hash, evidence: { issue: nr, hash } };
    }
    return command === 'set'
      ? setMark(port, nr, new Date().toISOString().slice(0, 10))
      : verifyMark(port, nr);
  } catch (error) {
    const e = error as { stderr?: string; message?: string };
    return {
      result: 'fail',
      reason: `#${nr} not read or written: ${
        String(e.stderr || e.message || error)
          .trim()
          .split('\n')[0]
      }`,
      evidence: { issue: nr },
    };
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url))
  await gateMain(main);
