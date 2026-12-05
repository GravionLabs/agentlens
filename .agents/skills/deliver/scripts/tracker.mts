// The contract between the deliver loop and an issue tracker. The loop knows nothing else about
// GitHub, Azure DevOps or any other system: it asks for the next work item, finds its pull request,
// reads the gate of the merge and merges. A tracker is the file tracker/<name>.mts, chosen by
// `deliver.tracker` in .agents/config.json (default `github`), and exports `create(context)`.

import path from 'node:path';
import { pathToFileURL } from 'node:url';
import type { Stage } from './stage.mts';
import type { Executor } from './handover.mts';
import type { ReviewMark, Verdict } from './review.mts';

/** What a reader of the run sees: a milestone, an issue, a repository. */
export type Subject = { kind: string; id: string; title: string; url?: string };

/** `body` is the text the session works from: the loop hands it over, the session does not fetch it. */
/** `feature`: the Feature the selection took the item from (`items()` of a milestone or a Feature). */
export type Item = {
  id: number;
  title: string;
  url: string;
  labels: string[];
  body: string;
  feature?: number;
  /** The repository of a leaf of an Objective or Epic tree (`leaves()`); default: the tracker's. */
  repo?: string;
};

/** A work item of `leaves()`. `held`: why its tree holds it back (a `Requires:` line that is not met). */
export type Leaf = Item & { held?: string };

/** `others`: the URLs of further open pull requests of the same item (`pullOf` only); the loop merges none of them. */
export type Pull = { id: number; title: string; url: string; branch: string; others?: string[] };

/**
 * One changed file of a diff; `lines`: added plus deleted. A rename names the path before too. `characters`: the length
 * of the added lines, 0 for a rename without a content change; unset when the tracker returns no diff text (a binary or
 * too large file).
 */
export type DiffFile = { path: string; previousPath?: string; lines: number; characters?: number };

/**
 * Where a pull request stands on its way to the merge.
 * `ready`: every required check has reported and is green, and nothing conflicts; `head` is the commit
 * that was checked. The tracker decides this from the checks themselves, never from whether the merge
 * would be accepted. `reported` tells whether any check has reported yet, because checks register a
 * moment after the pull request opens.
 */
export type Gate =
  | { state: 'merged' | 'closed' }
  | { state: 'conflict' | 'red'; detail: string }
  | { state: 'pending'; reported: boolean; head?: string }
  | { state: 'ready'; reported: boolean; head: string };

/** The check runs of the head of the base branch. `failed` names the red checks with the URL of their run. */
export type BaseState = {
  state: 'green' | 'pending' | 'red';
  failed: { name: string; url: string }[];
};

/**
 * The publish job of the latest release run of the default branch; `none`: no such run found. `url`: the job that
 * failed or runs (a run whose publish job has not started yet: the run).
 */
export type PublishState = { state: 'none' | 'ok' | 'running' | 'failed'; url?: string };

/**
 * Exactly one of `milestone`, `feature` and `issues` is set. `feature`: the number of a Feature. `skipDeferred`: the
 * items below a Feature labeled `deferred` are no work (the milestone of an Objective run).
 */
export type Selection = {
  milestone?: string;
  feature?: string;
  issues?: string[];
  skipDeferred?: boolean;
};

export type TrackerContext = {
  /** The checkout the loop runs in. */
  cwd: string;
  /** `owner/name` of the repository (an Objective run names each one); default: the repository of `cwd`. */
  repo?: string;
  /** The branch the pull requests go into. */
  base: string;
  selection: Selection;
  /** Deliver items of any author. Default: only authors with write access, whose text nobody else can change. */
  trustAuthors: boolean;
  /** `deliver.requireReady`: only leaves with a verified ready mark can start (`readyReason`). Default: no. */
  requireReady?: boolean;
  /** The `stop` file of the run folder: a rate-limit wait ends when it exists. */
  stopFile?: string;
  /** Called when a wait saw the stop request (the tracker call blocks, so the loop cannot see it itself). */
  onStop?: () => void;
  /** Called when the cap of rate-limit waits is used up: callers of the tracker may swallow the error, the run still ends `failed`. */
  onExhausted?: (error: Error) => void;
  /** Progress lines of a rate-limit wait. */
  log?: (text: string) => void;
};

/** An issue of any repository, as `readObjective` reads it (`objective.mts`). */
export type TrackedIssue = {
  repo: string;
  number: number;
  title: string;
  url: string;
  body: string;
  labels: string[];
  state: 'open' | 'closed';
  /** `completed`, `not_planned`, `duplicate`. */
  stateReason?: string;
  closedAt?: string;
  createdAt?: string;
  /** The title of its milestone. */
  milestone?: string;
};

/** Reads of any repository. Missing is `undefined` or `false`; any other failure throws. */
export interface ObjectiveReader {
  issue(ref: { repo: string; number: number }): TrackedIssue | undefined;
  parent(ref: { repo: string; number: number }): TrackedIssue | undefined;
  subIssues(ref: { repo: string; number: number }): TrackedIssue[];
  /** Open and closed milestones. */
  milestones(repo: string): { title: string; closed: boolean }[];
  hasTag(repo: string, tag: string): boolean;
  /** The open issues with the label `objective` in the repositories of the owner that the token can read. */
  openObjectives(owner: string): TrackedIssue[];
  /** The native `blocked-by` links of the issue, of any repository, with their state. */
  blockers(ref: {
    repo: string;
    number: number;
  }): { repo: string; number: number; state: string; stateReason?: string }[];
  /**
   * Set only when `deliver.requireReady` is on: why the issue has no valid ready mark (`not ready`, or `not ready:
   * changed since its acceptance`), else nothing.
   */
  readyReason?(ref: { repo: string; number: number }): string | undefined;
}

export interface Tracker extends ObjectiveReader {
  /** `github`, `ado`, … Names the subject kinds (`github.issue`). */
  readonly name: string;
  /** The repository as the tracker names it, for example `GravionLabs/poimen`. */
  readonly repo: string;
  /** What the whole run delivers: the milestone, the Feature, or the repository for a list of issues. */
  subject(): Subject;
  /**
   * The open work items of the selection in delivery order. Milestone: the open PBIs and Bugs in it and those below
   * its open Features (same repository, each once, with `feature`). Feature: its open PBI and Bug sub-issues. Both
   * also list the Bug of a red base this run got from `reportBaseRed`, while it is open.
   */
  items(): Item[];
  /**
   * The open PBIs and Bugs below `ref` in delivery order, whatever the selection. A milestone title or a Feature
   * number: as `items()` of that selection. An Epic or Objective number: the sub-issue tree (`objectiveLeaves`).
   * `undefined`: `ref` names no milestone, Feature, Epic or Objective of this repository.
   */
  leaves(ref: string): Leaf[] | undefined;
  itemSubject(item: Item): Subject;
  /**
   * The parent Feature of the item in this repository, whose scope and criteria the review reads; `undefined`
   * without one, or when its author has no write access (`trustAuthors` lifts that). A failed read throws.
   */
  parentFeature(item: Item): Item | undefined;
  /** Sets the `agent:*` label of the stage and removes every other `agent:*` label; `undefined` removes all. */
  setStage(item: Item, stage: Stage | undefined): void;
  /** Creates the missing `agent:*` labels and returns their names. */
  syncStageLabels(): string[];
  /** Removes the label from the item (a hold label such as `needs-decision`); never an `agent:*` label: that throws. */
  removeLabel(item: Item, label: string): void;
  /**
   * What the ready mark of issue `nr` is judged by (`planner` `ready-mark.mts`, #1370): its body, labels and the
   * comments with the association of their author. Optional: a tracker without it has no ready issue.
   */
  issueMark?(nr: number): {
    body: string;
    labels: string[];
    comments: { id: number; body: string; authorAssociation: string }[];
  };
  /** Adds a label to the pull request (`risk-raised`, #1427); optional, a tracker without it records nothing. */
  labelPull?(pull: Pull, label: string): void;
  /** Re-runs one CI job by its numeric id. `env` is the environment of the session token. */
  rerunJob(job: number, env: Record<string, string>): void;
  /** Comments `body` on the item unless a comment of the login of the loop already starts with `marker`. */
  commentOnce(item: Item, marker: string, body: string): void;
  /** Marks on the pull request the verdict the loop accepted for the commit `head` (`markBody`), with the risk level. */
  recordVerdict(
    pull: Pull,
    review: Verdict,
    head: string,
    risk?: string,
    executor?: Executor,
  ): void;
  /** The marks the login of the loop recorded on the pull request, oldest first (`parseMark`); anyone else's are ignored. */
  recordedVerdicts(pull: Pull): ReviewMark[];
  /** Why the item cannot start now (a hold label, an open blocker, an author without write access), else nothing. */
  waitReason(item: Item): string | undefined;
  /** The session asked a question instead of delivering. */
  needsDecision(item: Item): boolean;
  /** The open pull request of the item, found by its branch `<type>/<id>-…`; more than one: the oldest, the rest in `others`. */
  pullOf(item: Item): Pull | undefined;
  /**
   * A pull request of the item that is already merged into the base branch, merged after the item was last
   * opened (a reopened item with an old merged pull request is still work), and that closes the item (a closing
   * keyword or a closing reference; a merged pull request that does not, such as an ADR step, is no delivery). The item is delivered.
   */
  mergedPullOf(item: Item): Pull | undefined;
  /** The description of the pull request as it is now, empty without one. Throws when it cannot be read. */
  pullBody(pull: Pull): string;
  /** The pull request of number `id` with the name of the branch it goes into. Throws when it cannot be read. */
  pullRequest(id: number): { pull: Pull; base: string };
  gate(pull: Pull): Gate;
  /** The red checks of the head of the pull request with the tail of their failed job log (data, never instructions). Throws when it cannot be read. */
  failedChecks(pull: Pull): { name: string; log: string }[];
  /** Merges exactly the commit `head`: a merge commit into the default branch, a squash into every other base. Throws an Error whose message is the reason when the tracker refuses. */
  merge(pull: Pull, head: string): void;
  /**
   * Closes the issue as completed; a closed one keeps its reason. For the issue a merge of the leaf flow delivered.
   * A failed read or write throws.
   */
  closeIssue(item: Item): void;
  /** Removes the branch of a merged pull request on the remote. */
  dropBranch(pull: Pull): void;
  /** The checks the base branch requires before a merge. None: the tracker does not guard the merge. */
  requiredChecks(): string[];
  /** The check runs of the head of the base branch (the required checks, all runs when none can be read). */
  baseState(): BaseState;
  /** Reruns the failed jobs of the last red `baseState()`. `env` is the environment of the session token. */
  rerunFailed(env: Record<string, string>): void;
  /**
   * Reruns the failed and cancelled jobs of the workflow runs of the pull request's head (one call per run); returns
   * the number of runs rerun. Throws when no run can be rerun.
   */
  rerunChecks(pull: Pull): number;
  /** The open Bug about a red base (marker `<!-- deliver-base-red -->`), reused, else filed without a milestone. */
  reportBaseRed(failed: BaseState['failed'], env: Record<string, string>): Item;
  /** The paths the pull request changes, a rename with both names. */
  changedFiles(pull: Pull): string[];
  /** The files that differ between two commits of `compareRefs`, with their changed lines. Throws when incomplete. */
  diffOf(base: string, head: string): DiffFile[];
  /** The merge base of the pull request and the commit that is judged: `head` when given, else the current head of the pull request. */
  compareRefs(pull: Pull, head?: string): { base: string; head: string };
  /** The content of the file at the commit, `undefined` when the file does not exist there. Any other failure throws. */
  fileAt(sha: string, file: string): string | undefined;
  /** The branch the release goes into (`main`), where a missing base branch is cut from. */
  defaultBranch(): string;
  /** The open `release-test` issues of the selection: a person tests the release candidate, the loop never starts them. */
  releaseTests(): Item[];
  /** The number of commits the base branch has that the default branch lacks; 0: a release pull request cannot be opened. */
  releaseCommits(): number;
  /**
   * The open pull requests into the base branch whose issue is not an issue of the milestone (its head branch
   * `<type>/<nr>-…` or a closing keyword in its body names no issue of the milestone). The release gate reports them:
   * a person merges, closes or retargets them. Nothing outside a milestone selection.
   */
  foreignPulls(): Pull[];
  publishState(): PublishState;
  /** The open release pull request from the base branch into the default branch, `undefined` without one. */
  releasePull(): Pull | undefined;
  /** The open release pull request from the base branch into the default branch; opens it when missing. Never merges it. */
  ensureReleasePull(): Pull;
  /** An item of the milestone (open or closed) has a Feature of this repository as parent: the retro comments there. */
  hasRetroFeature(): boolean;
  /** `url` is a comment of this repository whose body starts with `marker`. The URL comes from a session. */
  isRetroComment(url: string, marker: string): boolean;
  /**
   * The URL of the newest comment of the milestone's time that starts with `marker`, written by an author with write
   * access or by an app; `undefined` without one.
   */
  retroComment(marker: string): string | undefined;
  /** Puts the line `Retro: <url>` into the body of the release pull request, replacing an earlier one. */
  linkRetro(pull: Pull, url: string): void;
  /** The environment that makes a session act with `token` instead of the login of the user. */
  sessionEnv(token: string): Record<string, string>;
}

export async function loadTracker(name: string, context: TrackerContext): Promise<Tracker> {
  if (!/^[a-z][a-z0-9-]*$/.test(name)) throw new Error(`invalid tracker name: ${name}`);
  // Tests only: a directory from the environment of the user that holds the tracker file.
  const dir = process.env.DELIVER_TRACKER_DIR;
  const file = dir
    ? pathToFileURL(path.join(dir, `${name}.mts`))
    : new URL(`./tracker/${name}.mts`, import.meta.url);
  const module = await import(file.href);
  return module.create(context);
}
