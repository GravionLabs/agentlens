// The frontier of the run of one repository (run-repository.mts): up to `slots.limit` items are worked at once, each
// in its own worktree. It is read again whenever one of them ends (merged, set aside, handed over): an item becomes
// ready when its blocker is merged and closed.
import { inPickOrder } from './gates/next-issue.mts';
import { progressLine } from './progress-bar.mts';
import { checkBase, planLines } from './repository-base.mts';
import { firstLine } from './repository-common.mts';
import { type LeafSetup, driveItem } from './repository-drive.mts';
import type { RepositoryRun } from './repository-run.mts';
import { awaitBlockers, awaitHandovers } from './repository-waits.mts';
import type { Item } from './tracker.mts';

type Frontier = {
  running: Map<number, Promise<void>>;
  /** The items started in this run (--max counts them). */
  started: number;
};

/** The plan before the first session: what starts, and what waits and why. */
export function logPlan(r: RepositoryRun): void {
  try {
    const plan = planLines(r);
    r.log(
      `plan: ${plan.startable} startable, ${plan.lines.length - plan.startable} waiting`,
      'info',
    );
    for (const line of plan.lines) r.log(`  ${line}`, 'info');
  } catch {
    // the frontier below reads the tracker again and sets the failure aside
  }
}

/**
 * Works the frontier until nothing can start. A milestone can grow during the run: before its release gate it is read
 * again, and new items are worked first. Returns the error that ends the run; the sessions of the other items end
 * with it, their items stay resumable by their labels.
 */
export async function workFrontier(r: RepositoryRun, leaf: LeafSetup): Promise<string | undefined> {
  const f: Frontier = { running: new Map(), started: 0 };
  const { milestone, max } = r.options;
  for (let first = true; ; first = false) {
    try {
      await round(r, leaf, f, first);
      // a stop, a dead harness or a red base starts nothing more: the running items end first
      await Promise.all(f.running.values());
    } catch (error) {
      if (f.running.size) {
        r.signal.request();
        await Promise.allSettled(f.running.values());
      }
      return firstLine(error);
    }
    if (!milestone || r.signal.stopped || r.harnessDead || r.baseBlocked) return undefined;
    if (max > 0 && f.started >= max) return undefined;
    let added: Item[] = [];
    try {
      added = grown(r);
    } catch (error) {
      // the gate below reads the milestone again and reports a failure
      r.log(`milestone ${milestone} not read again: ${firstLine(error)}`, 'warn');
    }
    if (added.length === 0) return undefined;
    r.total += added.length;
    r.progress();
    r.log(
      `milestone ${milestone} grew during the run: ${added.map((item) => `#${item.id}`).join(', ')} before its release gate`,
      'info',
    );
  }
}

/** The open items no frontier of this run has seen: added to the milestone after its last read. */
function grown(r: RepositoryRun): Item[] {
  const known = (id: number) =>
    r.isMerged(id) ||
    r.aside.has(id) ||
    r.handedOver.has(id) ||
    r.dropped.has(id) ||
    r.waiting.some((line) => line.startsWith(`#${id} `));
  return r.tracker.items().filter((item) => !known(item.id));
}

/** Starts what may start, and waits for an item to end, until nothing runs and nothing can start. */
async function round(
  r: RepositoryRun,
  leaf: LeafSetup,
  f: Frontier,
  first: boolean,
): Promise<void> {
  const { max } = r.options;
  for (; !r.signal.stopped && !r.harnessDead; first = false) {
    // an issue closes a moment after its merge: do not pick it again
    const open = r.tracker.items().filter((item) => !r.isMerged(item.id));
    if (first) {
      r.total = open.length;
      r.emit('progress', { done: 0, total: r.total, label: 'PBIs' });
    }
    const maxed = max > 0 && f.started >= max;
    const starts = await select(r, f, open, maxed);
    if (starts === undefined) return;
    for (const item of starts) start(r, leaf, f, item, open.length);
    if (f.running.size === 0) {
      // nothing runs and nothing can start: only handed-over pull requests are left (and what they block)
      if (maxed) return;
      if (await awaitHandovers(r)) continue;
      if (!(await awaitBlockers(r))) return;
      continue;
    }
    // the frontier is read again when an item ends
    await Promise.race(f.running.values());
  }
}

/** The items that start now, and every waiting one with its reason; `undefined` when a red base ends the run. */
async function select(
  r: RepositoryRun,
  f: Frontier,
  open: Item[],
  maxed: boolean,
): Promise<Item[] | undefined> {
  const { max } = r.options;
  const { running } = f;
  // the Bug of a red base runs alone: nothing else starts, and the base is read again after it
  const repairing = r.repairBug !== undefined && running.has(r.repairBug.id);
  // how many items start now: the free places, within --max
  const room =
    maxed || repairing
      ? 0
      : Math.min(r.slots.limit - running.size, max > 0 ? max - f.started : r.slots.limit);
  let starts: Item[] = [];
  let candidates = open.filter(
    (item) =>
      !running.has(item.id) &&
      !r.aside.has(item.id) &&
      !r.handedOver.has(item.id) &&
      !r.dropped.has(item.id),
  );
  if (room > 0) {
    const bug = await checkBase(r);
    if (r.baseBlocked) return undefined;
    if (bug) {
      // the Bug of a red base goes first (it may not be in the selection); the others wait for it
      starts = [open.find((item) => item.id === bug.id) ?? bug];
      candidates = [];
    }
  }
  r.waiting = [];
  for (const { item, reason } of inPickOrder(candidates, (i) => r.tracker.waitReason(i))) {
    if (reason) r.waiting.push(`#${item.id} ${reason}`);
    else if (starts.length < room) starts.push(item);
  }
  return starts;
}

function start(r: RepositoryRun, leaf: LeafSetup, f: Frontier, item: Item, open: number): void {
  r.log(`#${item.id} start: ${item.title} (${open} open)`, 'info');
  // x: the issues finished, set aside or running so far, plus this one; the log file is read at a fixed width
  const begun = r.merged.length + r.aside.size + r.handedOver.size + f.running.size + 1;
  const width = process.stdout.isTTY ? (process.stdout.columns ?? 80) : 80;
  r.log(progressLine(begun, r.total, width), 'info');
  r.emit('task.started', { task: `issue-${item.id}`, subject: r.tracker.itemSubject(item) });
  f.started += 1;
  // a failing tracker or git call sets the issue aside, it does not end the run
  const work = driveItem(r, leaf, item).finally(() => f.running.delete(item.id));
  f.running.set(item.id, work);
}
