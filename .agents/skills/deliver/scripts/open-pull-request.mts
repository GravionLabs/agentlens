#!/usr/bin/env node
// Opens or updates the pull request of a delivered issue from a body file (#1443), without a forked skill context.
// `node open-pull-request.mts --issue <nr> --base <branch> --body-file <file> [--issue-file <file>] [--branch <b>]`
// prints the URL of the pull request. Exit 1: refused with the reason or `gh` failed; 64: wrong usage.
import { execFileSync } from 'node:child_process';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { RISK_LEVELS, judgeRisk, riskOfBody } from './review.mts';

/** Runs `gh` with these arguments and returns its output. */
export type Gh = (...args: string[]) => string;

export type PullRequestInput = {
  issue: number;
  base: string;
  branch: string;
  /** The body the implementer wrote: `## Summary`, `## Changes`, `## Verification`, `## Risk`, `## Visual proof`. */
  body: string;
  /** The issue as text (`# <title>` first line, its `## Risk`); the title and the floor of the risk come from it. */
  issueText: string;
  /** `DELIVER_RUN`. */
  run?: string;
};

const LEVEL_PREFIX = /^\[(?:epic|feature|pbi|bug)\]\s*/i;
const REQUIRED = ['Summary', 'Changes', 'Verification', 'Risk', 'Visual proof'];

/** The title of the pull request: the issue title without its `[Level]` prefix, then ` (#<nr>)`. */
export function pullRequestTitle(issueText: string, issue: number): string {
  const first = /^#\s+(.+?)\s*$/m.exec(issueText)?.[1] ?? '';
  const summary = first.replace(LEVEL_PREFIX, '').replace(/\s*\(#\d+\)$/, '');
  if (!summary) throw new Error(`the issue #${issue} has no title`);
  return `${summary} (#${issue})`;
}

/** The reason the body is refused for, `undefined` when it passes. */
export function refusal(body: string, issueText: string): string | undefined {
  const missing = REQUIRED.filter(
    (name) => !new RegExp(`^##\\s+${name}\\s*#*\\s*$`, 'im').test(body),
  );
  if (missing.length)
    return `the body lacks the section ${missing.map((m) => `## ${m}`).join(', ')}`;
  const stated = riskOfBody(body);
  if (!stated)
    return `## Risk of the body has no "Level: ${RISK_LEVELS.join('|')}." line: the gates would hand the pull request to a person`;
  const risk = judgeRisk(body, issueText);
  const expected = risk.expected;
  if (expected && RISK_LEVELS.indexOf(stated) < RISK_LEVELS.indexOf(expected) && !risk.lowered)
    return `## Risk states ${stated}, below the ${expected} of the issue: state at least ${expected}, or add "Lowered: <why>" with a reason of three words or more`;
  return undefined;
}

/** The body of the pull request: the body file without its own `Closes` and `Run:` lines, then both. */
export function pullRequestBody(input: PullRequestInput): string {
  const kept = input.body
    .split(/\r?\n/)
    .filter(
      (line) => !/^\s*(Closes|Fixes|Resolves)\s+#\d+\s*$/i.test(line) && !/^Run:\s/.test(line),
    );
  while (kept.length && kept[kept.length - 1]?.trim() === '') kept.pop();
  return [
    ...kept,
    '',
    `Closes #${input.issue}`,
    ...(input.run ? [`Run: ${input.run}`] : []),
    '',
  ].join('\n');
}

/** Creates the pull request of the branch, or updates the open one (title and body): never a second one. */
export function openPullRequest(
  gh: Gh,
  input: PullRequestInput,
  writeBody: (text: string) => string,
): { url: string; created: boolean } {
  const reason = refusal(input.body, input.issueText);
  if (reason) throw new Error(`refused: ${reason}`);
  const title = pullRequestTitle(input.issueText, input.issue);
  const file = writeBody(pullRequestBody(input));
  const open = JSON.parse(
    gh(
      'pr',
      'list',
      '--head',
      input.branch,
      '--base',
      input.base,
      '--state',
      'open',
      '--json',
      'number,url',
    ) || '[]',
  ) as { number: number; url: string }[];
  const [existing] = open;
  if (existing) {
    gh('pr', 'edit', String(existing.number), '--title', title, '--body-file', file);
    return { url: existing.url, created: false };
  }
  const url = gh(
    'pr',
    'create',
    '--base',
    input.base,
    '--head',
    input.branch,
    '--title',
    title,
    '--body-file',
    file,
  );
  return { url: url.split(/\s+/).pop() ?? url, created: true };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: {
      issue: { type: 'string' },
      base: { type: 'string' },
      'body-file': { type: 'string' },
      'issue-file': { type: 'string' },
      branch: { type: 'string' },
    },
    strict: false,
  });
  const nr = Number(values.issue);
  if (
    !Number.isInteger(nr) ||
    nr < 1 ||
    typeof values.base !== 'string' ||
    typeof values['body-file'] !== 'string'
  ) {
    console.error(
      'usage: open-pull-request.mts --issue <nr> --base <branch> --body-file <file> [--issue-file <file>] [--branch <b>]',
    );
    process.exit(64);
  }
  const gh: Gh = (...args) =>
    execFileSync('gh', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  try {
    const branch =
      typeof values.branch === 'string'
        ? values.branch
        : execFileSync('git', ['branch', '--show-current'], { encoding: 'utf8' }).trim();
    if (!branch) throw new Error('no branch: pass --branch');
    const issueText =
      typeof values['issue-file'] === 'string'
        ? readFileSync(values['issue-file'], 'utf8')
        : (() => {
            const issue = JSON.parse(gh('issue', 'view', String(nr), '--json', 'title,body')) as {
              title: string;
              body: string;
            };
            return `# ${issue.title}\n\n${issue.body}`;
          })();
    const dir = process.env.TMPDIR || '/tmp';
    const result = openPullRequest(
      gh,
      {
        issue: nr,
        base: values.base,
        branch,
        body: readFileSync(values['body-file'], 'utf8'),
        issueText,
        run: process.env.DELIVER_RUN || undefined,
      },
      (text) => {
        const file = `${dir}/pr-body-${nr}-${process.pid}.md`;
        writeFileSync(file, text);
        return file;
      },
    );
    console.log(result.url);
  } catch (error) {
    const e = error as { stderr?: string; message: string };
    console.error(`open-pull-request: ${String(e.stderr || e.message).trim()}`);
    process.exit(1);
  }
}
