// The types and limits of the leaf flow (leaf.mts): the action a step returns, the result its caller passes back, the
// gates it calls and its input.
import type { Tone } from './events.mts';
import { guardCli } from './gates/guard.mts';
import { limits, type RunEvent } from './gates/limits.mts';
import { mergeApprovedCli } from './gates/merge-approved.mts';
import { mergeBaseGate } from './gates/merge-base.mts';
import { type MergedMeanwhile, mergedMeanwhile } from './gates/merged-meanwhile.mts';
import type { GateResult } from './gates/result.mts';
import { setStageGate } from './gates/stage.mts';
import { verifyVerdict } from './gates/verify-verdict.mts';
import type { EndClass } from './handover.mts';
import type { ConfigLayer, HarnessName } from './resolve-model.mts';
import type { Stage } from './stage.mts';
import type { Item, Tracker } from './tracker.mts';
import type { SessionInfo, Usage } from './worker-record.mts';

/** How long one wait for a worker lasts by default, in seconds: the default session timeout of the loop (90 minutes). */
export const STAGE_TIMEOUT_S = 90 * 60;
/**
 * The default session budget of one worker (`sessionSeconds`), from its `deliver.worker` event: a `timeout` waits
 * again within it, then the issue is handed over (the loop's session timeout). A start that gets no usable answer
 * within it ends.
 */
export const SESSION_BUDGET_S = STAGE_TIMEOUT_S;
/** How long a gate may answer `retry` before the flow ends: the merge wait of the loop (`--merge-minutes` 30). */
export const RETRY_LIMIT_S = 30 * 60;
/** The back-off of one wait after `retry`: half the time waited so far, within these bounds. */
export const BACKOFF_S = { min: 30, max: 300 } as const;
/** After this long in the merge, a ready gate without a reported check counts as reported, as in the loop. */
export const UNREPORTED_OK_S = 90;

export type Role = 'implementer' | 'reviewer';
export type { EndClass };

/**
 * What the caller executes next: a verb id of host-verbs.md, or `end`. `close` names the handles of workers whose
 * `succeeded` report the caller has read and whose step is over: the caller closes them before it executes the action
 * (host-verbs.md, "Closing a worker"). A worker that failed, is blocked or whose leaf is handed over is never named:
 * it stays open and the final report lists it.
 */
export type Action =
  | {
      do: 'start-worker';
      role: Role;
      /** The worker name. */
      name: string;
      brief: string;
      /** The branch of the worker's worktree. */
      branch: string;
      /** The branch the worktree starts from (implementer) or the base of the pull request (reviewer). */
      base: string;
      /** The reviewer's worktree is detached at this commit. */
      head?: string;
      model: string;
      /** The effort of the implementer's tier (`models.effort`), of a reviewer `deliver.review.effort`; absent when none. */
      effort?: string;
      /** Reviewer: the tier of the model, and `tierFrom` when the risk of the pull request decided it. */
      tier?: string;
      tierFrom?: string;
      /** The environment the worker writes its file to; the brief names it as well. */
      env: Record<string, string>;
      close?: string[];
    }
  /** No handles: a gate said `retry`; the caller waits `timeout` seconds and calls the step again. */
  | { do: 'wait-any'; handles: string[]; timeout: number; why?: string; close?: string[] }
  | { do: 'end'; report: Report; close?: string[] };

/** A worker whose terminal is not closed: the report of a run lists them. */
export type LeftOpen = { issue: number; name: string; handle: string };

export type Report = {
  issue: number;
  outcome: 'merged' | 'ended';
  reason: string;
  /** Every end without a merge: whose turn it is, or what went wrong. */
  class?: EndClass;
  /** The next step of a person, when the end names one (`planner refine <nr>` for an unready leaf). */
  next?: string;
  pr?: string;
  /** The gate whose word ended the flow, and that word; `merge-approved` `pass` when the step script merged. */
  gate?: string;
  result?: string;
  /** A hotfix: the back-merge the caller runs next (named, not run). */
  backmerge?: string;
  /** The workers of this issue left open (failed, blocked or handed over); absent when none. */
  open?: LeftOpen[];
  /** `report.md` of a run of its own: the path the caller names in its final message (#1367). */
  runReport?: string;
};

/**
 * The outcome of the previous verb: `start-worker` gives `handle` (or `error`), `wait-any` `handle`, `state` and the
 * worker's `report` (no handle after a wait without handles), with `blocked` its `question`.
 */
export type StepResult = {
  handle?: string;
  /** `start-worker`: the name the worker was started with; another name than the one asked for is refused. */
  name?: string;
  state?: 'done' | 'blocked' | 'error' | 'gone' | 'timeout';
  /** `wait-any` `done`: the worker's report, a path or the text. */
  report?: string;
  /** `wait-any` `blocked`: the worker's question. */
  question?: string;
  /** `wait-any` with `error`: the host ended the worker at the session limit; the reason names a session timeout. */
  timedOut?: boolean;
  error?: string;
  /**
   * `wait-any` `error`: the loop around the driver names a harness failure (it waited already); the same step starts
   * once more, as after every end without a result.
   */
  failure?: 'harness';
  /** The verdict file the reviewer names; the caller reads only the file of its round. */
  verdict?: string;
  /**
   * What the host knows of the worker's session (#1365), from `start-worker` or `wait-any`: its id (poimen
   * `get_terminal`, the Claude Code agent id), the harness and model it really ran, and the usage (agentlens by
   * session id, or the harness). Every field is optional: what is absent is left out of the events, never guessed.
   */
  session?: string;
  harness?: string;
  model?: string;
  usage?: Usage;
};

/** The gate scripts the flow calls, in-process as their CLIs run them. A test wraps them to see the calls. */
export type LeafGates = {
  stage(tracker: Tracker, item: Item, stage: Stage | undefined): GateResult;
  mergeBase(tracker: Tracker, issue: number, config: ProjectConfig): GateResult;
  mergedMeanwhile(input: MergedMeanwhile): GateResult;
  verifyVerdict(input: {
    content: string | undefined;
    reviewedHead: string;
    prHead: string;
  }): GateResult;
  /** Whether one more counted session of `kind` is allowed, from the events of the run. */
  limits(input: {
    events: RunEvent[];
    issue: number;
    kind: string;
    repo?: string;
    step?: string;
  }): GateResult;
  /** The guard CLI: its settings come from the config at the merge base of the pull request. */
  guard(args: string[]): Promise<GateResult>;
  /** The merge-approved CLI: the only path to a merge. */
  mergeApproved(args: string[]): Promise<GateResult>;
};

export const GATES: LeafGates = {
  // a missing label is created before it is set, as the CLI of the gate does
  stage: (tracker, item, stage) =>
    setStageGate(tracker, item, stage, { createLabels: stage !== undefined }),
  mergeBase: (tracker, issue, config) => mergeBaseGate(tracker, issue, { config }),
  mergedMeanwhile,
  verifyVerdict: (input) => {
    const { result, reason, evidence } = verifyVerdict(input);
    return { result, reason, evidence };
  },
  limits,
  guard: guardCli,
  mergeApproved: mergeApprovedCli,
};

export type ProjectConfig = {
  deliver?: {
    base?: string;
    tracker?: string;
    harness?: string;
    review?: unknown;
    requireReady?: boolean;
    workerEnv?: unknown;
  };
};

export type EventView = {
  read(): RunEvent[];
  emit(type: string, body?: Record<string, unknown>, tone?: Tone): void;
};

export type LeafInput = {
  /** The tracker of the caller's checkout. */
  tracker: Tracker;
  /** The tracker for pull requests into `base` (`pullOf` looks only there); default `tracker`. */
  trackerAt?: (base: string) => Tracker | Promise<Tracker>;
  /** The events directory (event-dir.mts); the run file is `<events>/<run>.jsonl`. */
  events: string | undefined;
  /**
   * A run whose file holds several repositories (an Objective run of the loop): `read` gives the events of this one
   * with unqualified task ids, `emit` writes one and qualifies it. Without it the run file is read and written here.
   */
  view?: EventView;
  issue: number;
  run: string;
  result?: StepResult;
  /** The caller's checkout, default the working directory. The run folder is `<git-common-dir>/deliver/<run>`. */
  cwd?: string;
  runDir?: string;
  /** The project config of the caller's checkout (`deliver.base`, `deliver.harness`). */
  config?: ProjectConfig;
  /** The model config layers (`readLayers`). */
  layers?: ConfigLayer[];
  /**
   * The harness the caller starts reviewers on, when it starts them itself (the loop). A `start-worker` action names no
   * harness: without it a reviewer runs `deliver.harness`, and `deliver.review.harness` picks no model.
   */
  reviewHarness?: HarnessName;
  gates?: Partial<LeafGates>;
  /** The clock of the events and of the waits after `retry`, in milliseconds; default `Date.now`. */
  now?: () => number;
  /** The session budget of one worker in seconds (the loop's `--session-minutes`); default `SESSION_BUDGET_S`. */
  sessionSeconds?: number;
  /** Another issue of the run whose merge step has not ended (`isMerging`): no second merge starts beside it. */
  merging?: () => number | undefined;
  /** A leaf run of its own (`step.mts leaf`): `progress` 0/1 at its start and 1/1 at its end (#1363). */
  progress?: boolean;
  /**
   * The caller's own session (`step.mts --lead <file>`, #1365): written to `run.finished` of a run of its own with
   * the end of the run.
   */
  lead?: SessionInfo;
  /** `--report`: write `report.md` of the run at its end (#1456); off by default. */
  report?: boolean;
};

export const RUN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
/** The steps a worker runs. */
export const WORKER_STEP = /^(implement|fix-\d+|review-\d+)$/;
/** The gates whose `owner` hands the issue over; `owner` of another gate ends the task. */
export const HANDOVER_GATES = new Set(['guard', 'merge-approved', 'limits']);

export type Body = Record<string, unknown>;
export type HandoverOptions = {
  word?: string;
  /** The class of a hand-over that is no merge for a person (`planned` is `owner-merges`); default `failed`. */
  endClass?: EndClass;
  /** A person merges the pull request (`deliver.handover`); decided by the gate, never by worker text. */
  planned?: boolean;
  /** Events that follow the hand-over event. */
  before?: () => void;
  /** The head of the pull request the hand-over names; default the commit of the last review. */
  head?: string;
  /** Every open pull request of the issue the comment names (two open ones); default the one of the task. */
  pulls?: string[];
};
/** Two open pull requests of one issue: a person closes the stale one (the reason of the loop). */
export const MORE_PULLS = 'more than one open pull request';

/** The worker a leaf flow is at: its start is not answered yet, or it runs since `since` (milliseconds). */
export type OpenWorker = { name: string; handle?: string; since?: number };
