// The work of one repository in a deliver run: each issue is driven through the leaf flow (leaf.mts)
// (leaf-driver.mts, process-host.mts). Up to `parallel` issues are worked at once, merges one at a time; the state is
// read from the tracker whenever an issue ends. The run only remembers what it set aside. `deliver-loop.mts` parses the
// arguments and calls `runRepository` once.
// Tracker: tracker.mts. Progress events: events.mts. Review settings: review.mts. Issue stage: stage.mts, gates/stage.mts.
// Model of each session: session-models.mts. Comments on the issue: handover.mts. Stop request: stop-signal.mts.
// Parallel sessions and the merge lock: parallel.mts.
// The parts, in the order of a run: repository-run.mts (the state of the run), repository-base.mts (the base branch,
// the plan, a dry run), repository-frontier.mts (the items at once), repository-drive.mts (one item through the leaf
// flow), repository-waits.mts (waits, repair of a handed-over pull request), repository-sessions.mts and
// repository-stream.mts (the sessions the loop starts itself), repository-triage.mts (triage, retro),
// repository-release.mts (the release of a milestone) and repository-summary.mts (the end of the run).
import { mkdirSync } from 'node:fs';
import path from 'node:path';
import {
  // the waits after a harness failure in a row (gates/limits.mts bounds the restarts of the step flow by their number)
  HARNESS_WAITS_MINUTES,
} from './gates/limits.mts';
import { dryRun, ensureBase } from './repository-base.mts';
import { firstLine } from './repository-common.mts';
import { leafSetup } from './repository-drive.mts';
import { logPlan, workFrontier } from './repository-frontier.mts';
import { endCases, release } from './repository-release.mts';
import { RepositoryRun } from './repository-run.mts';
import type { RepositoryContext, RepositoryResult } from './repository-types.mts';
import { summarize } from './repository-summary.mts';
import { repairHandedOver } from './repository-waits.mts';
import { sweepScratch } from './scratch.mts';

export {
  type Output,
  PHASES,
  type Phase,
  type Tone,
  attempt,
  createOutput,
  firstLine,
  phaseMinutes,
  roleOfWorker,
  run,
  titleOf,
} from './repository-common.mts';
export type {
  EventSink,
  RepositoryContext,
  RepositoryOptions,
  RepositoryResult,
} from './repository-types.mts';

/** A run that ends before it started: the message goes to stderr. */
function ended(exitCode: number, message?: string): RepositoryResult {
  if (message) console.error(message);
  return {
    exitCode,
    merged: [],
    aside: new Map(),
    waiting: [],
    needsYou: [],
    handedOver: new Map(),
    triaged: [],
  };
}

export async function runRepository(context: RepositoryContext): Promise<RepositoryResult> {
  const r = new RepositoryRun(context, HARNESS_WAITS_MINUTES);
  const { tracker, signal } = r;
  const { base, allowNoRequiredChecks } = r.options;
  const cut = ensureBase(r);
  if (cut.error) return ended(3, cut.error);
  const required = tracker.requiredChecks();
  if (required.length === 0 && !allowNoRequiredChecks) {
    return ended(
      3,
      `${base} requires no checks in ${tracker.repo}, so nothing guards the merge: add a ruleset with required checks, or pass --allow-no-required-checks`,
    );
  }
  if (r.options.dryRun) {
    const error = dryRun(r, required);
    return error ? ended(64, error) : ended(0);
  }
  if (!openRun(r, cut.note))
    return ended(64, 'the loop needs an events directory (AGENT_EVENTS_DIR)');
  try {
    const created = tracker.syncStageLabels();
    if (created.length) r.log(`labels created: ${created.join(', ')}`, 'info');
  } catch (error) {
    r.log(`agent:* labels not synced: ${firstLine(error)}`, 'warn');
  }
  signal.watch(path.join(r.runDir, 'stop'));
  const leaf = leafSetup(r);
  logPlan(r);
  const failed = await workFrontier(r, leaf);
  if (failed !== undefined) {
    r.emit('run.finished', { outcome: 'failed', text: failed.slice(0, 300) }, 'danger');
    r.log(`run failed: ${failed}`, 'bad');
    return ended(1);
  }
  // Before the run ends: a pull request handed over earlier may conflict with the base by now. One repair session
  // per pull request and run; the loop never merges it, the person does.
  if (!signal.stopped && !r.harnessDead && !r.baseBlocked) {
    for (const nr of r.handedPulls.keys()) await repairHandedOver(r, nr);
  }
  const done = await release(r);
  await endCases(r, done);
  return summarize(r, done);
}

/**
 * Opens the run: its folder and log file, the sweep of scratch directories of ended runs, the events and `run.started`.
 * False without an events directory: the events are the state of the step script, without them it cannot run.
 */
function openRun(r: RepositoryRun, cutNote: string | undefined): boolean {
  const { runDir, tracker, log } = r;
  mkdirSync(runDir, { recursive: true });
  r.context.out.toFile(path.join(path.dirname(runDir), 'loop.log'));
  // the temp dirs a killed run left behind (scratch.mts removes only those whose run and session are gone)
  const leftovers = sweepScratch();
  if (leftovers.removed.length)
    log(`removed scratch directories of ended runs: ${leftovers.removed.length}`, 'dim');
  for (const failed of leftovers.failed) log(`scratch directory not removed: ${failed}`, 'warn');
  // the run id of the events is a UUIDv7 (agent-events contract); the run folder keeps `runId`
  const { run: eventRun, dir: eventDir, origin } = r.openEvents();
  if (!eventDir) return false;
  log(
    `run ${r.context.runId} in ${tracker.repo}, models: ${r.modelLine}, results: ${path.join(runDir, 'results.jsonl')}`,
    'dim',
  );
  log(`events: run ${eventRun} in ${eventDir}`, 'dim');
  log(
    `parallel: up to ${r.slots.limit} sessions at once${r.context.slots ? ' in this repository' : ''}, one merge at a time`,
    'dim',
  );
  if (cutNote) log(cutNote, 'info');
  if (!r.context.token.name) {
    log(
      'the session uses your own login: set DELIVER_APP_ID with DELIVER_APP_KEY_FILE or DELIVER_APP_KEY_COMMAND (GitHub App), or DELIVER_SESSION_TOKEN',
      'warn',
    );
  }
  r.emit('run.started', {
    profiles: ['deliver@2'],
    origin,
    host: {
      'jsonl-file.pid': String(process.pid),
      ...(process.env.POIMEN_TERMINAL_ID
        ? { 'poimen.terminal': process.env.POIMEN_TERMINAL_ID }
        : {}),
    },
    agent: { harness: r.options.harnessName, model: r.standard.implement.model },
    subject: tracker.subject(),
  });
  return true;
}
