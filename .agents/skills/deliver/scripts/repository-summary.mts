// The summary of the run of one repository (run-repository.mts): what needs a person, the lines of the log, the
// worktrees swept, the last line of results.jsonl, `run.finished` and the exit code.
import { appendFileSync } from 'node:fs';
import path from 'node:path';
import { PHASES } from './repository-common.mts';
import { type Release, clean as isClean } from './repository-release.mts';
import type { RepositoryRun } from './repository-run.mts';
import type { RepositoryResult } from './repository-types.mts';
import { sweepWorktrees } from './worktrees.mts';

type Status = NonNullable<RepositoryResult['status']>;

/**
 * What needs a person, an issue of level high first: a person looks at it before the rest. A handed-over one has its
 * own line, and one a person merged was looked at.
 */
function needsYou(r: RepositoryRun): string[] {
  const isHigh = (nr: number) => r.risks.get(nr) === 'high';
  const highRisk = [...r.risks.keys()]
    .filter((nr) => isHigh(nr) && !r.handedOver.has(nr) && !r.mergedByPerson.has(nr))
    .map((nr) => `#${nr} risk high`);
  const handedLines = [...r.handedOver]
    .sort(([a], [b]) => Number(isHigh(b)) - Number(isHigh(a)))
    .map(([nr, why]) => `#${nr} ${why}`);
  return [...highRisk, ...handedLines, ...r.needsYou, ...r.triageNeeds];
}

/** The open PBIs that wait for a handed-over pull request: their blockers name its issue. */
function waitingFor(r: RepositoryRun): Map<number, string[]> {
  const waiting = new Map<number, string[]>();
  for (const nr of r.handedOver.keys()) {
    const dependents = r.waiting.filter((line) => {
      const blockers = /^#\d+ blocked by (.*)$/.exec(line)?.[1]?.split(', ') ?? [];
      return blockers.some((ref) => ref === `#${nr}` || ref === `${r.tracker.repo}#${nr}`);
    });
    if (dependents.length) waiting.set(nr, dependents);
  }
  return waiting;
}

const list = (lines: string[]) => lines.map((line) => `\n  ${line}`).join('');

/** The lines of the end of the run. */
function report(r: RepositoryRun, done: Release, waiting: Map<number, string[]>): void {
  const { say, merged, aside, triaged } = r;
  say('');
  say(`minutes per phase: ${PHASES.map((phase) => `${phase} ${r.phaseTotals[phase]}`).join(', ')}`);
  say(`merged (${merged.length}):${list(merged)}`, merged.length ? 'ok' : undefined);
  say(
    `set aside (${aside.size}):${[...aside].map(([nr, why]) => `\n  #${nr} ${why}`).join('')}`,
    aside.size ? 'bad' : undefined,
  );
  say(`waiting (${r.waiting.length}):${list(r.waiting)}`, r.waiting.length ? 'warn' : undefined);
  if (triaged.length) say(`triaged (${triaged.length}):${list(triaged)}`, 'info');
  if (done.error) say(`release pull request failed: ${done.error}`, 'bad');
  if (done.retro.failed) say(`retro failed: ${done.retro.failed}`, 'warn');
  say(
    `needs you (${r.needsYou.length}):${list(r.needsYou)}`,
    r.needsYou.length ? 'warn' : undefined,
  );
  if (r.baseBlocked) {
    say(`blocked: ${r.baseBlocked}`, 'bad');
  }
  for (const [nr, dependents] of waiting) {
    say(
      `waiting for the handed-over pull request of #${nr} (${dependents.length}):${list(dependents)}`,
      'warn',
    );
  }
  if (r.handedOver.size) {
    say(
      'next step: merge the pull request above yourself, then run /deliver again or start the loop again with the same arguments',
      'warn',
    );
  }
}

/** Done, blocked (a red base, an issue set aside, an error) or waiting for a handed-over pull request. */
function statusOf(r: RepositoryRun, done: Release, clean: boolean): Status {
  if (r.harnessDead) return 'failed';
  if (clean) return 'done';
  return !r.baseBlocked && !done.error && r.aside.size === 0 && r.handedOver.size > 0
    ? 'waiting-for-handed-over'
    : 'blocked';
}

/** The last line of the log: the status of the run. */
function statusLine(r: RepositoryRun, status: Status): void {
  if (r.signal.stopped) return;
  r.say(
    status === 'done'
      ? 'done'
      : status === 'failed'
        ? `failed: the harness failed ${r.harnessDead?.count} times in a row, last exit code ${r.harnessDead?.exit}`
        : status === 'blocked'
          ? 'blocked'
          : 'waiting for a handed-over PR: merge it, then run /deliver again',
    status === 'done' ? 'ok' : status === 'blocked' || status === 'failed' ? 'bad' : 'warn',
  );
}

/** The worktrees of this run, except those of handed-over issues; what stays is named with its reason. */
function sweep(r: RepositoryRun): void {
  if (r.options.dryRun) return;
  const swept = sweepWorktrees(r.root, {
    want: (nr) => nr !== undefined && r.worked.has(nr) && !r.handedOver.has(nr),
  });
  for (const w of swept) if (!w.removed) r.log(`worktree kept: ${w.dir} (${w.reason})`, 'warn');
  for (const nr of r.handedOver.keys()) r.log(`#${nr} worktree kept: handed over`, 'dim');
}

/** The end of the run: the summary, the last line of results.jsonl, `run.finished` and the result. */
export function summarize(r: RepositoryRun, done: Release): RepositoryResult {
  const clean = isClean(r, done);
  r.needsYou = needsYou(r);
  const waiting = waitingFor(r);
  report(r, done, waiting);
  const status = statusOf(r, done, clean);
  statusLine(r, status);
  sweep(r);
  const { stopped } = r.signal;
  appendFileSync(
    path.join(r.runDir, 'results.jsonl'),
    `${JSON.stringify({
      run: 'finished',
      status,
      handedOver: [...r.handedOver.keys()],
      waitingFor: Object.fromEntries(waiting),
      ...(done.retro.url && { retro: done.retro.url }),
      ...(done.retro.failed && { retroFailed: done.retro.failed }),
    })}\n`,
  );
  // An incomplete run (issues set aside or waiting) is no success: the agent-events format has no
  // other outcome for it than `failed`; the counts are in the text. OSC 7501 shows it as `done` with
  // `tone=warning`; only `reason: 'deliver.harness'` (the harness failed) is an `error`.
  r.emit(
    'run.finished',
    {
      outcome: stopped ? 'cancelled' : clean ? 'succeeded' : 'failed',
      ...(stopped || clean
        ? {}
        : { reason: status === 'failed' ? 'deliver.harness' : 'deliver.incomplete' }),
      text: `${status}: merged ${r.merged.length}, set aside ${r.aside.size}, waiting ${r.waiting.length}${r.needsYou.length ? `, needs you ${r.needsYou.length}` : ''}`,
    },
    stopped ? 'neutral' : clean ? 'success' : 'warning',
  );
  const exitCode = stopped
    ? 130
    : clean
      ? 0
      : status === 'failed'
        ? 5
        : status === 'waiting-for-handed-over'
          ? 3
          : 2;
  const { merged, aside, handedOver, triaged } = r;
  return {
    exitCode,
    status,
    merged,
    aside,
    waiting: r.waiting,
    needsYou: r.needsYou,
    handedOver,
    triaged,
  };
}
