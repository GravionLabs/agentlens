// One issue of the run of one repository (run-repository.mts) through the leaf flow (#1194): leaf.mts orders the
// flow of the item, the driver (leaf-driver.mts) runs its verbs as child processes (process-host.mts). Labels, events,
// gates, limits, hand-over and merge happen in `leafStep`; the loop around the driver keeps the frontier, the stop
// request, the slots and the output of the run.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { reasonCode } from './events.mts';
import { HANDS_OFF, guardCli } from './gates/guard.mts';
import { readRunEvents } from './gates/limits.mts';
import { mergeApprovedCli } from './gates/merge-approved.mts';
import { mergedMeanwhile } from './gates/merged-meanwhile.mts';
import { type LeafGates, type ProjectConfig, type StepResult, leafStep } from './leaf.mts';
import { driveLeaf } from './leaf-driver.mts';
import { unitEvents } from './objective-report.mts';
import { type WorkerStart, commandOf, lightReviewOf, processHost } from './process-host.mts';
import { promptPath } from './process.mts';
import {
  HARNESS_FAILED,
  RESULT_GRACE_MS,
  SESSION_MS_OVERRIDE,
  type Session,
  TICK_MS,
  firstLine,
  seeStop,
} from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import { plainLine, render } from './repository-stream.mts';
import { triage } from './repository-triage.mts';
import { writeResult } from './repository-results.mts';
import { cleanup, untilClosed } from './repository-waits.mts';
import { type HarnessName, readLayers } from './resolve-model.mts';
import { type Item, type Pull, type Tracker, loadTracker } from './tracker.mts';
import { workerEnv } from './worker-env.mts';

/** What every item of the run passes to the leaf flow. */
export type LeafSetup = {
  config: ProjectConfig;
  /** The tracker of pull requests into `at` (a hotfix goes into another base than the run). */
  trackerAt: (at: string) => Tracker | Promise<Tracker>;
  /** One second of waiting lasts TICK_MS: the clock of the step script runs at the same pace. */
  clock: () => number;
};

type Host = ReturnType<typeof processHost>;
type Outcome = Awaited<ReturnType<typeof driveLeaf>> | { error: string };

/**
 * The setup of the leaf flow for the run: `deliver.workerEnv` of this repository (a refused name is wrong input,
 * UsageError, before any session starts) and `deliver.review.issueNote`, the summary of a review round on the issue,
 * off by default (#1456).
 */
export function leafSetup(r: RepositoryRun): LeafSetup {
  const { root, tracker, options } = r;
  const project = (() => {
    try {
      return JSON.parse(readFileSync(path.join(root, '.agents/config.json'), 'utf8')).deliver;
    } catch {
      return undefined; // no project config
    }
  })();
  const config: ProjectConfig = {
    deliver: {
      base: options.base,
      tracker: tracker.name,
      harness: options.harnessName,
      review: {
        harness: options.review.harnessName,
        model: options.review.model,
        issueNote: project?.review?.issueNote === true,
      },
      workerEnv: workerEnv(project),
    },
  };
  const trackers = new Map<string, Promise<Tracker>>();
  const trackerAt = (at: string): Tracker | Promise<Tracker> => {
    if (at === options.base) return tracker;
    if (!trackers.has(at))
      trackers.set(
        at,
        loadTracker(tracker.name, {
          cwd: root,
          ...(options.unit && { repo: options.unit.repo }),
          base: at,
          selection: {},
          trustAuthors: false,
          log: (text) => r.log(text, 'warn'),
        }),
      );
    return trackers.get(at)!;
  };
  const start = Date.now();
  return { config, trackerAt, clock: () => start + ((Date.now() - start) * 1000) / TICK_MS };
}

/** The prompt of a worker: the command of its brief (a review names its Feature file) with the issue file. */
function workerPrompt(r: RepositoryRun, item: Item, brief: string) {
  const command = commandOf(brief);
  if (!command) return undefined;
  const issueFile = path.join(r.runDir, `${item.id}.issue.md`);
  writeFileSync(issueFile, `# ${item.title}\n\n${item.url}\n\n${item.body}\n`);
  // a light review (#1444) is a line of the brief, not part of the command
  const light = lightReviewOf(brief);
  return `${command} --issue-file ${promptPath(issueFile)}${light ? `\n\n${light}` : ''}`;
}

/** The child-process host of the workers of one item. */
function hostOf(r: RepositoryRun, item: Item): Host {
  const { harness, review, harnessOverride, sessionMinutes } = r.options;
  const shown: Session = {
    exit: null,
    turns: 0,
    costUsd: 0,
    peakContext: 0,
    model: '',
    tier: r.standard.implement.tier,
  };
  return processHost({
    root: r.root,
    runDir: r.runDir,
    command: ({ role, prompt, model, effort }) =>
      harnessOverride
        ? [...harnessOverride, prompt]
        : role === 'reviewer'
          ? review.harness.command({ prompt, model, effort: review.effort })
          : harness.command({ prompt, model, effort }),
    prompt: (start) => workerPrompt(r, item, start.brief),
    env: () => r.sessionEnv(),
    acquire: () => r.slots.acquire(),
    stopped: () => r.signal.stopped,
    enlist: (stop) => r.signal.enlist(stop),
    sessionMs: SESSION_MS_OVERRIDE ?? sessionMinutes * 60_000,
    graceMs: RESULT_GRACE_MS,
    tickMs: TICK_MS,
    onLine: (_, line) => {
      if (harness.claudeStream) render(r.say, line, shown);
      else {
        const plain = plainLine(line);
        if (plain) r.say(`  ${plain}`);
      }
    },
  });
}

/**
 * What the loop knows and the step script does not: the worktree of the issue, and the repository of a unit (the
 * gate CLIs read it from the checkout of the process). `checks` adds the time the merge gate spends waiting for the
 * checks of the pull request.
 */
function gatesOf(
  r: RepositoryRun,
  worktree: string,
  checks: (ms: number) => void,
): Partial<LeafGates> {
  const unit = r.options.unit;
  const inRepo = unit ? ['--repo', unit.repo] : [];
  return {
    // what was merged since the worktree of the issue was created; a new one has nothing to name
    mergedMeanwhile: (input) =>
      existsSync(worktree)
        ? mergedMeanwhile({ ...input, workspace: worktree })
        : { result: 'pass', reason: 'new worktree', evidence: { commits: [], files: [] } },
    guard: (args) => guardCli([...args, ...inRepo]),
    // a stop request that came in during a read of the gate stops the merge
    mergeApproved: async (args) => {
      const begun = Date.now();
      try {
        return await mergeApprovedCli([...args, ...inRepo], async () => {
          await seeStop();
          return r.signal.stopped
            ? { result: 'retry', reason: 'stopped', evidence: { stopped: true } }
            : undefined;
        });
      } finally {
        checks(Date.now() - begun);
      }
    },
  };
}

/** One call of the step script for the item; one step at a time in the repository (merges are one at a time). */
function stepper(r: RepositoryRun, leaf: LeafSetup, item: Item, gates: Partial<LeafGates>) {
  const { unit, review, sessionMinutes } = r.options;
  const { eventDir, eventRun } = r;
  // the first step is the start of the item: it reads the tracker, whatever `agent:*` stage it is in (#1312)
  return (result: StepResult | undefined) =>
    // one step at a time in the repository: the run file has one writer at a time, merges are one at a time
    r.mergeLock.run(() =>
      leafStep({
        tracker: r.tracker,
        trackerAt: leaf.trackerAt,
        events: eventDir,
        // the file of an Objective run holds every repository: this one sees its own, and writes through its sink
        ...(unit && {
          view: {
            read: () => unitEvents(readRunEvents(eventDir!, eventRun) ?? [], unit.repo),
            emit: r.context.events.emit,
          },
        }),
        issue: item.id,
        run: eventRun,
        result,
        cwd: r.root,
        runDir: r.runDir,
        config: leaf.config,
        // the loop builds the command of the reviewer itself
        reviewHarness: review.harnessName as HarnessName,
        layers: readLayers(unit?.modelRoot ?? r.root),
        gates,
        now: leaf.clock,
        sessionSeconds: sessionMinutes * 60,
      }),
    );
}

/**
 * The verbs of the host, with the harness failures of the loop (exit ≠ 0 without a result line, no timeout): the
 * loop around the driver waits 5, 15 and 60 minutes before the step script sees the failure, named
 * `failure: 'harness'` (the step gets its one second try), and the fourth in a row ends the run. The driver passes
 * the outcome on unchanged. A session that left its work behind (the implementer's pull request, the reviewer's
 * verdict file) is no harness failure, as in `runSession`: its outcome goes on without a wait.
 */
function harnessAware(r: RepositoryRun, item: Item, host: Host): Host {
  const startedWorkers = new Map<string, WorkerStart>();
  const deliveredBy = (handle: string): boolean => {
    const start = startedWorkers.get(handle);
    if (!start) return false;
    if (start.role === 'reviewer') {
      const file = start.env.DELIVER_REVIEW_FILE;
      return file !== undefined && existsSync(file);
    }
    try {
      return Boolean(r.tracker.pullOf(item));
    } catch {
      return false;
    }
  };
  return {
    ...host,
    startWorker: async (start: WorkerStart) => {
      const result = await host.startWorker(start);
      if (result.handle) startedWorkers.set(result.handle, start);
      return result;
    },
    waitAny: async (handles: string[], timeout: number) => {
      const result = await host.waitAny(handles, timeout);
      const session = host.sessions().find((s) => s.handle === result.handle);
      if (!session || r.signal.stopped) return result;
      if (result.state === 'done') r.harnessWorked();
      else if (
        result.state === 'error' &&
        session.exit !== 0 &&
        !session.timedOut &&
        !deliveredBy(result.handle!)
      ) {
        if (await r.harnessFailed(item.id, session.exit, 'then the step script goes on'))
          return result;
        return { ...result, failure: 'harness' as const };
      }
      return result;
    },
  };
}

/** One item through the leaf driver; what its end means for the run is kept as `settle` keeps it. */
export async function driveItem(r: RepositoryRun, leaf: LeafSetup, item: Item): Promise<void> {
  const started = Date.now();
  const host = hostOf(r, item);
  const worktree = r.worktree(item.id);
  r.worked.add(item.id);
  // the time the merge gate spends (waiting for the checks of the pull request), summed over its calls
  let checksMs = 0;
  const gates = gatesOf(r, worktree, (ms) => (checksMs += ms));
  let outcome: Outcome;
  try {
    outcome = await driveLeaf({
      step: stepper(r, leaf, item, gates),
      host: harnessAware(r, item, host),
      stopped: () => r.signal.stopped || r.harnessDead !== undefined,
    });
  } catch (error) {
    outcome = r.signal.stopped ? { stopped: true } : { error: firstLine(error) };
  } finally {
    await host.stop();
  }
  let pull: Pull | undefined;
  try {
    pull = r.tracker.pullOf(item) ?? r.tracker.mergedPullOf(item);
  } catch {
    // the line of the issue names no pull request
  }
  if (pull) r.readRisk(item.id, pull, item.body);
  const reason = await settle(r, item, outcome, pull);
  // not merged: the worktree may hold work that is not pushed
  if (reason) r.log(`#${item.id} worktree kept: ${worktree}`, 'warn');
  writeResult(r, item, host, { started, checksMs, reason, pull });
  r.progress();
  // its dependents become ready once the tracker closed it
  if (!reason) await untilClosed(r, item.id);
}

/** What the end of an item means for the run; the reason it was not merged, none when it was. */
async function settle(
  r: RepositoryRun,
  item: Item,
  outcome: Outcome,
  pull: Pull | undefined,
): Promise<string | undefined> {
  const task = `issue-${item.id}`;
  const at = pull ? `, ${pull.url}` : '';
  if ('stopped' in outcome && !r.signal.stopped && r.harnessDead) {
    // the run ends: the item keeps its stage, the next run resumes it
    r.aside.set(item.id, `${HARNESS_FAILED}${at}`);
    r.log(`#${item.id} set aside: ${HARNESS_FAILED}`, 'bad');
    r.emit('task.finished', { task, outcome: 'skipped', text: HARNESS_FAILED }, 'warning');
    return HARNESS_FAILED;
  }
  if ('stopped' in outcome) {
    r.log(`#${item.id} stopped: not merged${at}`, 'warn');
    r.emit('task.finished', { task, outcome: 'cancelled', text: 'stopped' });
    return 'stopped';
  }
  if ('error' in outcome) {
    const reason = `error: ${outcome.error}`;
    r.aside.set(item.id, `${reason}${at}`);
    r.log(`#${item.id} set aside: ${reason}`, 'bad');
    r.emit('task.finished', { task, outcome: 'skipped', text: reason }, 'warning');
    return reason;
  }
  if (outcome.report.outcome === 'merged') {
    const pr = outcome.report.pr ?? pull?.url;
    const risk = r.risks.get(item.id);
    r.merged.push(`#${item.id} ${pr}${r.risks.has(item.id) ? ` (risk ${risk})` : ''}`);
    r.log(`#${item.id} merged: ${pr}`, 'ok');
    if (pull) {
      try {
        cleanup(r, item, pull);
      } catch (error) {
        r.log(`#${item.id} cleanup: ${firstLine(error)}`, 'warn');
      }
    }
    return undefined;
  }
  return handedBack(r, item, outcome.report, pull);
}

/**
 * The step script wrote the end (a hand-over: label, comment, events; a refused start: the task only): the run keeps
 * where the item stands. The class of the end decides, never the text: findings of a review can say anything.
 */
async function handedBack(
  r: RepositoryRun,
  item: Item,
  report: { reason: string; class?: string; pr?: string },
  pull: Pull | undefined,
): Promise<string> {
  const { reason } = report;
  const planned = report.class === 'owner-merges';
  const at = planned ? reason.lastIndexOf(HANDS_OFF) : -1;
  const why = at < 0 ? reason : reason.slice(0, at);
  const pr = report.pr ?? pull?.url;
  (planned ? r.handedOver : r.aside).set(item.id, `${why}${pr ? `, ${pr}` : ''}`);
  if (planned && pull) r.handedPulls.set(item.id, { item, pull });
  r.log(
    planned
      ? `#${item.id} handed over: ${why}, merge it yourself`
      : `#${item.id} set aside: ${reason}`,
    planned ? 'warn' : 'bad',
  );
  r.blocked(r.blockedReason(`aside-${item.id}`), `#${item.id} set aside: ${reason}`);
  if (planned || reasonCode(why) === 'deliver.needs-decision')
    await triage(
      r,
      {
        kind: planned ? 'handover' : 'needs-decision',
        repo: r.tracker.repo,
        issue: item.id,
        ...(pr && { pr }),
        reason: reasonCode(why),
        text: why.slice(0, 1000),
      },
      item,
    );
  return reason;
}
