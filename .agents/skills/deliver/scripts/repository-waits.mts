// The waits of the run of one repository (run-repository.mts): for a merged issue to close, for handed-over pull
// requests a person merges, and for blockers of open leaves; and the repair of a handed-over pull request that
// conflicts with the base.
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { CLOSED } from './gates/merge-approved.mts';
import {
  MORE_PULLS,
  type Session,
  TICK_MS,
  attempt,
  firstLine,
  run,
  sleep,
} from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import { repairConflict } from './repository-sessions.mts';
import { sweepWorktrees } from './worktrees.mts';
import type { Gate, Item, Pull } from './tracker.mts';

/** An issue is merged: its worktrees go, unless one holds work that is not pushed (kept and named). */
export function cleanup(r: RepositoryRun, item: Item, pull: Pull): void {
  const kept = sweepWorktrees(r.root, { want: (nr) => nr === item.id }).filter((w) => !w.removed);
  for (const w of kept) r.log(`#${item.id} worktree kept: ${w.dir} (${w.reason})`, 'warn');
  if (kept.length === 0) attempt('git', ['branch', '-D', pull.branch], r.root);
  r.tracker.dropBranch(pull);
}

/** The tracker closes an issue a moment after its merge; until then it still blocks its dependents. */
export async function untilClosed(r: RepositoryRun, id: number): Promise<void> {
  for (let second = 0; second < 120 && !r.signal.stopped; second += 5) {
    let closed = false;
    try {
      closed = !r.tracker.items().some((item) => item.id === id);
    } catch {
      // asked again
    }
    if (closed) break;
    for (let wait = 0; wait < 5 && !r.signal.stopped; wait++) await sleep(1);
  }
}

/**
 * One repair session for a handed-over pull request that conflicts with the base (at most one per pull request and
 * run); the note goes into the hand-over reason and the line of the issue in results.jsonl. The loop never merges it.
 */
export async function repairHandedOver(r: RepositoryRun, nr: number): Promise<void> {
  const entry = r.handedPulls.get(nr);
  const reason = r.handedOver.get(nr);
  if (!entry || r.signal.stopped || r.harnessDead || !reason || reason.includes(MORE_PULLS)) return;
  const { item, pull } = entry;
  const worktree = r.worktree(nr);
  if (!existsSync(worktree))
    run('git', ['worktree', 'add', '--detach', worktree, `origin/${r.options.base}`], r.root);
  const sessions: Session[] = [];
  const repaired = await repairConflict(r, item, pull, worktree, sessions).catch(
    (error) => `conflict not repaired: ${firstLine(error)}`,
  );
  if (!repaired) return;
  r.mark(item, 'handed-over');
  r.log(
    `#${nr} ${repaired}, handed over`,
    repaired.startsWith('conflict repaired') ? 'info' : 'warn',
  );
  r.handedOver.set(nr, `${repaired}, ${reason}`);
  r.tell(item, pull, `${repaired}, ${reason}`, true);
  // the line of the issue in results.jsonl says it too
  const file = path.join(r.runDir, 'results.jsonl');
  const rows = readFileSync(file, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((line) => {
      const row = JSON.parse(line) as Record<string, unknown>;
      if (row.issue !== nr || typeof row.reason !== 'string') return line;
      const all = [...((row.sessions as Session[]) ?? []), ...sessions];
      return JSON.stringify({ ...row, reason: `${repaired}, ${row.reason}`, sessions: all });
    });
  writeFileSync(file, `${rows.join('\n')}\n`);
}

/** The end of a wait of `minutes`, by the clock of the tests. */
const deadline = (minutes: number) =>
  Date.now() + minutes * 60_000 * Math.max(TICK_MS / 1000, 0.0001);

/**
 * Nothing can start and pull requests are handed over: polls them every 60 s for up to `handoverMinutes`.
 * A merged one counts as merged, a closed one is set aside, a conflicting one gets its repair session.
 * Returns true when one was merged or closed (the loop looks for the next issue), false on time over or stop.
 */
export async function awaitHandovers(r: RepositoryRun): Promise<boolean> {
  const minutes = r.options.handoverMinutes;
  if (minutes === 0 || r.handedPulls.size === 0) return false;
  const until = deadline(minutes);
  const names = () =>
    [...r.handedPulls.values()].map(({ item, pull }) => `#${item.id} ${pull.url}`).join(', ');
  r.log(`waiting for handed-over pull requests (up to ${minutes} min): ${names()}`, 'warn');
  r.emit(
    'attention',
    {
      id: 'handover-wait',
      reason: 'deliver.handed-over',
      text: `waiting for you to merge: ${names()}`,
      needsYou: true,
      links: [...r.handedPulls.values()].map(({ pull }) => ({
        rel: 'pull-request',
        url: pull.url,
      })),
    },
    'warning',
  );
  while (!r.signal.stopped && !r.harnessDead && Date.now() < until) {
    let changed = false;
    for (const [nr, { item, pull }] of r.handedPulls) {
      let gate: Gate | undefined;
      try {
        gate = r.tracker.gate(pull);
      } catch {
        // a failing read is no verdict: asked again
      }
      if (r.signal.stopped) return false;
      if (gate?.state === 'merged') {
        await mergedByPerson(r, nr, item, pull);
        changed = true;
      } else if (gate?.state === 'closed') {
        closedByPerson(r, nr, item, pull);
        changed = true;
      } else if (gate?.state === 'conflict') {
        await repairHandedOver(r, nr);
      }
    }
    if (changed || r.handedPulls.size === 0) return changed;
    for (let second = 0; second < 60 && !r.signal.stopped && Date.now() < until; second++)
      await sleep(1);
  }
  return false;
}

/** The line of a handed-over issue a person ended, in results.jsonl. */
function appendRow(r: RepositoryRun, nr: number, item: Item, pull: Pull, more: object): void {
  const row = { issue: nr, title: item.title, pr: pull.url, minutes: 0, sessions: [] };
  appendFileSync(path.join(r.runDir, 'results.jsonl'), `${JSON.stringify({ ...row, ...more })}\n`);
}

/** A handed-over pull request a person merged: it counts as merged. */
async function mergedByPerson(r: RepositoryRun, nr: number, item: Item, pull: Pull) {
  r.handedOver.delete(nr);
  r.handedPulls.delete(nr);
  r.mergedByPerson.add(nr);
  r.merged.push(`#${nr} ${pull.url}`);
  r.log(`#${nr} merged by a person: ${pull.url}`, 'ok');
  r.mark(item, 'merged');
  appendRow(r, nr, item, pull, { outcome: 'merged' });
  cleanup(r, item, pull);
  r.emitMerged(nr, pull.url);
  r.progress();
  await untilClosed(r, nr);
}

/** A handed-over pull request a person closed: the issue is set aside. */
function closedByPerson(r: RepositoryRun, nr: number, item: Item, pull: Pull) {
  r.handedOver.delete(nr);
  r.handedPulls.delete(nr);
  r.aside.set(nr, `closed by a person, ${pull.url}`);
  r.log(`#${nr} set aside: closed by a person, ${pull.url}`, 'bad');
  r.tell(item, pull, CLOSED, false);
  r.emitSetAside('aside', nr, pull.url, CLOSED);
  appendRow(r, nr, item, pull, { outcome: 'aside', reason: 'closed by a person' });
}

/** Why a waiting leaf stays without a change by itself: a hold of a person, an author without write access. */
const NO_WAIT = /^#\d+ (needs-decision|interactive|author has no write access)\b/;

/**
 * Nothing runs, nothing can start and open leaves wait for a blocker, a `Requires:` or readiness: reads the tracker
 * every 60 s for up to `waitMinutes`. Leaves held by `needs-decision` or `interactive` alone do not count.
 * Returns true when something may start now (the loop selects again), false on time over, stop or nothing to wait for.
 */
export async function awaitBlockers(r: RepositoryRun): Promise<boolean> {
  const { waitMinutes, unit, dryRun } = r.options;
  const pending = () => r.waiting.filter((line) => !NO_WAIT.test(line));
  if (waitMinutes === 0 || unit || dryRun || pending().length === 0) return false;
  const until = deadline(waitMinutes);
  r.log(`waiting for blockers (up to ${waitMinutes} min): ${pending().length} leaves`, 'warn');
  r.emit(
    'attention',
    {
      id: 'blockers-wait',
      reason: 'deliver.waiting',
      text: `waiting for blockers: ${pending().join('; ')}`.slice(0, 1000),
      needsYou: true,
    },
    'warning',
  );
  while (!r.signal.stopped && !r.harnessDead && Date.now() < until) {
    for (let second = 0; second < 60 && !r.signal.stopped && Date.now() < until; second++)
      await sleep(1);
    if (r.signal.stopped) return false;
    try {
      const open = r.tracker
        .items()
        .filter((item) => !r.isMerged(item.id))
        .filter(
          (item) => !r.aside.has(item.id) && !r.handedOver.has(item.id) && !r.dropped.has(item.id),
        );
      const now: string[] = [];
      let startable = false;
      for (const item of open) {
        const reason = r.tracker.waitReason(item);
        if (reason) now.push(`#${item.id} ${reason}`);
        else startable = true;
      }
      if (startable) return true;
      r.waiting = now;
      if (pending().length === 0) return false;
    } catch {
      // a failing read is no verdict: asked again
    }
  }
  return false;
}
