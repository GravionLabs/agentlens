// The base branch of the run of one repository (run-repository.mts): it exists (a missing `release/next` is cut),
// it requires checks, and it is green before an issue starts (a red one is rerun once, then repaired by a Bug).
import { BASE_REPAIRS } from './gates/limits.mts';
import { inPickOrder } from './gates/next-issue.mts';
import { attempt, firstLine, run, sleep } from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import type { BaseState, Item } from './tracker.mts';

/**
 * The base exists on origin: after every release the merge deletes release/next, which is cut again from the default
 * branch, as github-release cut does. Returns the note of a cut, or the error that ends the run.
 */
export function ensureBase(r: RepositoryRun): { note?: string; error?: string } {
  const { root, tracker } = r;
  const { base, dryRun } = r.options;
  if (attempt('git', ['ls-remote', '--exit-code', '--heads', 'origin', base], root) !== undefined)
    return {};
  if (base !== 'release/next') return { error: `${base} is missing on origin` };
  if (dryRun) {
    console.log(`${base} is missing on origin, the loop cuts it from the default branch`);
    return {};
  }
  try {
    const target = tracker.defaultBranch();
    run('git', ['fetch', '--quiet', 'origin', target], root);
    run('git', ['push', '--quiet', 'origin', `origin/${target}:refs/heads/${base}`], root);
    return { note: `${base} was missing on origin: cut from ${target}` };
  } catch (error) {
    return { error: `${base} is missing on origin and could not be cut: ${firstLine(error)}` };
  }
}

/** The plan: the startable items in order, then every waiting one with its reason. Throws when the tracker fails. */
export function planLines(r: RepositoryRun): { lines: string[]; startable: number } {
  const { tracker } = r;
  const { milestone } = r.options;
  const rows = [...inPickOrder(tracker.items(), (i) => tracker.waitReason(i))].map(
    ({ item, reason }) => {
      // where a milestone or a Feature selection took the item from
      const from = item.feature ? ` (Feature #${item.feature})` : milestone ? ' (milestone)' : '';
      return { reason, line: `#${item.id} ${reason ?? 'ready'}${from}: ${item.title}` };
    },
  );
  const ready = rows.filter((row) => !row.reason);
  const held = rows.filter((row) => row.reason);
  return {
    lines: [...ready, ...held].map((row) => row.line),
    startable: ready.length,
  };
}

/** A dry run: the plan and the settings of the run, nothing else. Returns the error that ends it. */
export function dryRun(r: RepositoryRun, required: string[]): string | undefined {
  try {
    for (const line of planLines(r).lines) console.log(line);
  } catch (error) {
    return `tracker: ${firstLine(error)}`;
  }
  const { harnessName, harness, review, milestone, retro, base, parallel, protectedPaths } =
    r.options;
  const { implement, review: reviewModel } = r.standard;
  console.log(
    `harness: ${harnessName} (${harness.command({ prompt: '/deliver <nr> …', ...implement }).join(' ')})`,
  );
  console.log(
    `review: ${review.harnessName} (${review.harness.command({ prompt: '/deliver-review <nr> …', model: reviewModel.model, effort: review.effort }).join(' ')})`,
  );
  console.log(`models: ${r.modelLine}`);
  if (milestone)
    console.log(`retro: ${retro.enabled ? `after the last merge, model ${retro.model}` : 'off'}`);
  console.log(`tracker: ${r.tracker.name}, base: ${base}, parallel: ${parallel}`);
  console.log(`required checks: ${required.join(', ') || 'none'}`);
  console.log(`session token: ${r.context.token.name ?? 'none, the session uses your login'}`);
  console.log(`protected paths: ${protectedPaths.join(' ')}`);
  return undefined;
}

const readBase = (r: RepositoryRun): BaseState | undefined => {
  try {
    return r.tracker.baseState();
  } catch (error) {
    // a failing tracker call is no verdict: the issue starts
    r.log(`${r.options.base} state unreadable: ${firstLine(error)}`, 'warn');
    return undefined;
  }
};

/** Reads the base until its checks are no longer pending (or the merge time is over). */
async function settleBase(r: RepositoryRun): Promise<BaseState | undefined> {
  const start = Date.now();
  for (;;) {
    const state = readBase(r);
    if (!state || state.state !== 'pending' || r.signal.stopped) return state;
    if (Date.now() - start > r.options.mergeMinutes * 60_000) return state;
    for (let second = 0; second < 30 && !r.signal.stopped; second++) await sleep(1);
  }
}

const names = (failed: BaseState['failed']) => [...new Set(failed.map((f) => f.name))].join(', ');

/**
 * The base branch is checked before every issue: a red base would set every pull request aside. A red one is rerun
 * once, then a Bug is filed and delivered first; at most BASE_REPAIRS repairs per run. Returns the Bug to deliver
 * first when the base is red, else nothing; sets `baseBlocked` when the run must end.
 */
export async function checkBase(r: RepositoryRun): Promise<Item | undefined> {
  const BASE = r.options.base;
  let state = readBase(r);
  if (state?.state === 'pending' && r.repairBug) state = await settleBase(r);
  if (!state || state.state === 'pending') return undefined;
  if (state.state === 'green') {
    r.repairBug = undefined;
    return undefined;
  }
  const blocked = (failed: BaseState['failed'], why = '') => {
    r.baseBlocked = `${BASE} is red (${names(failed)})${why}${r.repairBug ? `, Bug ${r.repairBug.url}` : ''}`;
    return undefined;
  };
  // red again after its repair: no second rerun, no second Bug
  if (r.repairBug) return blocked(state.failed, ' after its repair');
  r.log(`${BASE} is red (${names(state.failed)}), reruns the failed jobs`, 'warn');
  try {
    r.tracker.rerunFailed(await r.actEnv());
    for (let second = 0; second < 30 && !r.signal.stopped; second++) await sleep(1);
    state = (await settleBase(r)) ?? state;
  } catch (error) {
    r.log(`${BASE} rerun failed: ${firstLine(error)}`, 'warn');
  }
  if (state.state !== 'red') {
    if (state.state === 'green') r.log(`${BASE}: green after rerun (flake)`, 'ok');
    return undefined;
  }
  if (r.repairs >= BASE_REPAIRS) return blocked(state.failed, `: ${BASE_REPAIRS} repairs used`);
  try {
    r.repairBug = r.tracker.reportBaseRed(state.failed, await r.actEnv());
  } catch (error) {
    return blocked(state.failed, `: no Bug filed (${firstLine(error)})`);
  }
  r.repairs += 1;
  r.log(`${BASE} is still red: delivers ${r.repairBug.url} first`, 'warn');
  return r.repairBug;
}
