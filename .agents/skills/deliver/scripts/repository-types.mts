// The types of the run of one repository (run-repository.mts): what it is given and what it returns.
import type { tokenSource as makeSource } from './app-token.mts';
import type { Origin } from './event-dir.mts';
import type { Emit } from './events.mts';
import type { Harness } from './harness.mts';
import type { MergeLocks, Slots } from './parallel.mts';
import type { Report } from './program-status.mts';
import type { Output } from './repository-common.mts';
import type { ReviewSettings, retroSettings } from './review.mts';
import type { sessionModels } from './session-models.mts';
import type { StopSignal } from './stop-signal.mts';
import type { Tracker } from './tracker.mts';
import type { TriageRun } from './triage.mts';

/** What the run of one repository is given; the CLI (deliver-loop.mts) builds it from the flags and the config. */
export type RepositoryOptions = {
  /** Exactly one is set. */
  milestone?: string;
  feature?: string;
  issues?: string;
  /** The base branch of the pull requests. */
  base: string;
  dryRun: boolean;
  allowNoRequiredChecks: boolean;
  /** At most this many issues, 0: no limit. */
  max: number;
  /** At most this many role sessions at once in this repository (`deliver.parallel`, `--parallel`); 1 works one issue after the other. */
  parallel: number;
  sessionMinutes: number;
  mergeMinutes: number;
  handoverMinutes: number;
  /** How long a run waits for blockers of open leaves to close (`deliver.waitMinutes`); 0 ends it at once. */
  waitMinutes: number;
  harnessName: string;
  harness: Harness;
  review: ReviewSettings;
  models: ReturnType<typeof sessionModels>;
  retro: ReturnType<typeof retroSettings>;
  protectedPaths: string[];
  /** Tests only: the harness command from DELIVER_HARNESS (the prompt is appended). */
  harnessOverride?: string[];
  /** An Objective run: its attention cases go to `deliver-triage`, each once across the units of the run. */
  triage?: TriageRun;
  /**
   * A unit of an Objective run: `root` is a bare clone of `repo`, so the leaf flow names the repository to its
   * tracker and gates and reads the model layers of `modelRoot`, the checkout of the run.
   */
  unit?: { repo: string; modelRoot: string };
};
/** The events of the run: nothing is written before `open` (a dry run writes none). */
export type EventSink = {
  open(): { run: string; dir: string | undefined; origin: Origin };
  emit: Emit;
};
export type RepositoryContext = {
  /** The checkout of the repository. */
  root: string;
  options: RepositoryOptions;
  tracker: Tracker;
  /** The token of the sessions: minted (GitHub App) or fixed; `name` names the source, none: the login of the user. */
  token: { source?: ReturnType<typeof makeSource>; fixed?: string; name?: string };
  runId: string;
  runDir: string;
  events: EventSink;
  /** OSC 7501 to the controlling terminal (program-status.mts). */
  status: (report: Report) => void;
  signal: StopSignal;
  out: Output;
  /** One merge at a time per repository and base branch; repositories of one run share them. Default: of this run. */
  mergeLocks?: MergeLocks;
  /** The role sessions of a run over several repositories (an Objective, `maxSessions`): this one also stays within `parallel`. */
  slots?: Slots;
};
export type RepositoryResult = {
  /** 0 done, 2 blocked, 3 waiting for a handed-over pull request (or refused), 5 harness failed, 130 stopped; 1 error, 64 usage. */
  exitCode: number;
  status?: 'done' | 'blocked' | 'failed' | 'waiting-for-handed-over';
  merged: string[];
  aside: Map<number, string>;
  waiting: string[];
  needsYou: string[];
  handedOver: Map<number, string>;
  /** What the triage of the run applied: an answer, an item dropped from the run, a CI job re-run. */
  triaged: string[];
};
