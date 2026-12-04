// The state of one call of the leaf flow (leaf.mts): its input, the events of the run and of the task, the gates and
// what the task knows of its pull request. The functions here read and record; every end of a task is in leaf.mts.
import { runOrigin } from './event-dir.mts';
import { readRunEvents, type RunEvent } from './gates/limits.mts';
import { type GateResult, UsageError } from './gates/result.mts';
import { type EndClass, handoverNote, leafExecutor } from './handover.mts';
import {
  eventWriter,
  fieldsOf,
  runFolder,
  seqOf,
  stepName,
  str,
  viewWriter,
} from './leaf-events.mts';
import {
  type Action,
  type Body,
  GATES,
  type HandoverOptions,
  type LeafGates,
  type LeafInput,
  type ProjectConfig,
  type Role,
  RUN,
  SESSION_BUDGET_S,
  type StepResult,
  WORKER_STEP,
} from './leaf-types.mts';
import { judgeRisk } from './review.mts';
import type { Item, Pull, Tracker } from './tracker.mts';

export type Emit = (type: string, body?: Body, tone?: string) => void;

export type LeafState = {
  input: LeafInput;
  tracker: Tracker;
  issue: number;
  result: StepResult | undefined;
  gates: LeafGates;
  now: () => number;
  budget: number;
  cwd: string;
  runDir: string;
  config: ProjectConfig;
  repo: string;
  task: string;
  /** Every event of the run; `emit` appends to it. */
  all: RunEvent[];
  emit: Emit;
  /** The worker steps of the task, its `implement` step and its review rounds, as the call found them. */
  steps: RunEvent[];
  implement: RunEvent | undefined;
  reviews: RunEvent[];
  backmerge: string | undefined;
  pr: string | undefined;
  /** The pull request `pr` names, once known. */
  prNumber: number | undefined;
  /** The pull request whose checks the merge gate reads, once the review finished. */
  merge?: { at: Tracker; pull: Pull; head: string };
};

/** The step the task is at: its last worker step and the tracker of its base. */
export type StepAt = {
  current: RunEvent;
  /** The `implement` step, else the current one: the base, branch and model of the task. */
  started: RunEvent;
  name: string;
  cd: Body;
  role: Role;
  /** A step that ran before (a restart writes a new `step.started`): only what follows it belongs to it. */
  after: (event: RunEvent) => boolean;
  isFinished: boolean;
  workers: RunEvent[];
  base: string;
  at: Tracker;
};

export type FinishOptions = {
  gate?: string;
  word?: string;
  merged?: boolean;
  endClass?: EndClass;
  next?: string;
};

/** The ends of a task and the words of its gates; leaf.mts makes them for each call. */
export type Flow = {
  finish: (reason: string, options?: FinishOptions) => Action;
  completeHandover: (event: RunEvent) => Action;
  handOver: (reason: string, gate?: string, options?: HandoverOptions) => Action;
  end: (reason: string, options?: { gate?: string; word?: string; merged?: boolean }) => Action;
  waitOrEnd: (name: string, gate: GateResult) => Action;
  decide: (name: string, gate: GateResult) => Action | undefined;
  beforeSession: (at: Tracker, pull: Pull) => Promise<Action | undefined>;
};

/** The state of one call. Throws for wrong input (the CLI reports `usage`). */
export function openStep(input: LeafInput): LeafState {
  const { tracker, issue, run, result } = input;
  if (!Number.isInteger(issue) || issue < 1) throw new UsageError(`no issue number: ${issue}`);
  if (!RUN.test(run)) throw new UsageError(`no run id: ${run}`);
  if (!input.events)
    throw new UsageError('no events directory: set AGENT_EVENTS_DIR (the events are the state)');
  const given = { ...GATES, ...input.gates };
  const now = input.now ?? Date.now;
  const cwd = input.cwd ?? process.cwd();
  const { view } = input;
  const all = view ? view.read() : (readRunEvents(input.events, run) ?? []);
  const s = {
    input,
    tracker,
    issue,
    result,
    gates: given,
    now,
    budget: input.sessionSeconds ?? SESSION_BUDGET_S,
    cwd,
    runDir: input.runDir ?? runFolder(cwd, run),
    config: input.config ?? {},
    repo: tracker.repo,
    task: `issue-${issue}`,
    all,
    emit: view ? viewWriter(view, all) : eventWriter(input.events, run, all, now),
  } as LeafState;
  s.gates = {
    ...given,
    mergeBase: (...args) => record(s, 'merge-base', given.mergeBase(...args)),
    guard: async (args) => record(s, 'guard', await given.guard(args)),
    mergeApproved: async (args) => record(s, 'merge-approved', await given.mergeApproved(args)),
  };
  s.steps = history(s).filter(
    (event) => event.type === 'step.started' && WORKER_STEP.test(stepName(event)),
  );
  s.implement = s.steps.find((event) => stepName(event) === 'implement');
  s.reviews = s.steps.filter((event) => fieldsOf(event, 'deliver').role === 'reviewer');
  s.backmerge = str(fieldsOf(s.implement, 'deliver').backmerge);
  s.pr = str(fieldsOf(s.reviews.at(-1), 'deliver').pr);
  s.prNumber = Number(fieldsOf(s.reviews.at(-1), 'deliver').number) || undefined;
  return s;
}

/** The step the task is at, and the tracker of pull requests into its base. */
export async function stepAt(s: LeafState, current: RunEvent): Promise<StepAt> {
  const started = s.implement ?? current;
  const name = stepName(current);
  const after = (event: RunEvent) => seqOf(event) > seqOf(current);
  const base = String(fieldsOf(started, 'deliver').base);
  return {
    current,
    started,
    name,
    cd: fieldsOf(current, 'deliver'),
    role: String(fieldsOf(current, 'deliver').role) as Role,
    after,
    isFinished: ofType(s, 'step.finished').some(
      (event) => stepName(event) === name && after(event),
    ),
    workers: s.all.filter((event) => event.type === 'deliver.worker'),
    base,
    at: await trackerAt(s, base),
  };
}

/** The tracker of pull requests into `base`. */
export const trackerAt = (s: LeafState, base: string): Tracker | Promise<Tracker> =>
  (s.input.trackerAt ?? (() => s.tracker))(base);

/** The events of the task since its last `task.started`: an earlier task of the issue in the run is history. */
export function history(s: LeafState): RunEvent[] {
  const mine = s.all.filter((event) => event.task === s.task);
  const from = seqOf(mine.filter((event) => event.type === 'task.started').at(-1));
  return mine.filter((event) => seqOf(event) >= from);
}

export const ofType = (s: LeafState, type: string): RunEvent[] =>
  history(s).filter((event) => event.type === type);

/** Events without a task that name the issue under `deliver`, since the task started. */
export function about(s: LeafState, type: string): RunEvent[] {
  return s.all.filter((event) => {
    const d = fieldsOf(event, 'deliver');
    return (
      event.type === type &&
      d.issue === s.issue &&
      (d.repo ?? s.repo) === s.repo &&
      seqOf(event) > seqOf(history(s)[0])
    );
  });
}

/**
 * The `deliver.gate` event of a result, passing ones too (#1244). It names no task, so no count, decision or wait
 * reads it; the same word again before the next event of the task (a repeated call, a retry) is not written.
 */
function record(s: LeafState, gate: string, found: GateResult): GateResult {
  const { repo, issue } = s;
  const since = seqOf(history(s).at(-1));
  const known = s.all.some((event) => {
    const d = fieldsOf(event, 'deliver');
    return (
      event.type === 'deliver.gate' &&
      seqOf(event) > since &&
      d.repo === repo &&
      d.issue === issue &&
      d.gate === gate &&
      d.result === found.result
    );
  });
  if (!known) s.emit('deliver.gate', { deliver: { repo, issue, gate, result: found.result } });
  return found;
}

export const itemOf = (s: LeafState, title = ''): Item => ({
  id: s.issue,
  title,
  url: '',
  labels: [],
  body: '',
});

/** A `task.started` without its `task.finished`: the task runs. */
const taskOpen = (s: LeafState) =>
  ofType(s, 'task.started').length > 0 && ofType(s, 'task.finished').length === 0;

export function startRun(s: LeafState, found: { title: string; url: string }): void {
  const subject = () => s.tracker.itemSubject({ ...itemOf(s, found.title), url: found.url });
  if (!s.all.some((event) => event.type === 'run.started'))
    s.emit('run.started', {
      profiles: ['deliver@2'],
      origin: runOrigin(s.cwd),
      subject: subject(),
    });
  if (!taskOpen(s)) {
    s.emit('task.started', { task: s.task, subject: subject() });
    progress(s, 0);
  }
}

/** `progress` of a leaf run of its own, never twice with the same count. */
export function progress(s: LeafState, done: number): void {
  if (!s.input.progress) return;
  const last = s.all
    .filter((event) => event.type === 'progress' && event.task === undefined)
    .at(-1);
  if (last?.done === done && last?.total === 1) return;
  s.emit('progress', { done, total: 1, label: 'PBIs' });
}

/** The level `## Risk` of the pull request states now; unknown without one or when unreadable. */
export function statedRisk(s: LeafState, number = s.prNumber): string | undefined {
  if (!number) return undefined;
  try {
    const body = s.tracker.issue({ repo: s.repo, number: s.issue })?.body ?? '';
    return judgeRisk(
      s.tracker.pullBody({ id: Number(number), title: '', url: '', branch: '' }),
      body,
    ).level;
  } catch {
    return undefined;
  }
}

/** Seconds since an event was written, by the clock of the run. */
export const elapsed = (s: LeafState, event: RunEvent): number =>
  Math.max(0, (s.now() - (Date.parse(String(event.ts ?? '')) || s.now())) / 1000);

/** The `deliver` fields of the `task.finished` of an end. */
export function finishFields(s: LeafState, { gate, word, endClass, next }: FinishOptions): Body {
  const { repo, issue, pr, backmerge } = s;
  return {
    repo,
    issue,
    ...(endClass && { class: endClass }),
    ...(next && { next }),
    ...(pr && { pr }),
    ...(gate && { gate }),
    ...(word && { result: word }),
    ...(backmerge && { backmerge }),
    ...(endClass === 'refused' && { refused: true }),
  };
}

/** The body of the `deliver.handover` or `deliver.aside` event of a hand-over whose reason is `why`. */
export function handoverBody(
  s: LeafState,
  why: string,
  code: string,
  gate: string | undefined,
  { word = 'owner', endClass, planned = false, head, pulls }: HandoverOptions,
): Body {
  const { repo, issue, pr, prNumber } = s;
  return {
    reason: code,
    text: why.slice(0, 1000),
    deliver: {
      repo,
      issue,
      class: planned ? 'owner-merges' : (endClass ?? 'failed'),
      ...(pr && { pr }),
      ...(prNumber && { number: prNumber }),
      ...(code === 'deliver.needs-decision' && { hold: 'needs-decision' }),
      head: head ?? str(fieldsOf(s.reviews.at(-1), 'deliver').head) ?? 'none',
      ...(pulls && { pulls }),
      ...(gate && { gate }),
      ...(word && { result: word }),
    },
  };
}

/**
 * The label and comment of a hand-over whose event is written (both repeat safely); a failing one is a note, as in
 * the loop: it never undoes the hand-over.
 */
export function handoverNotes(
  s: LeafState,
  event: RunEvent,
): { why: string; planned: boolean; endClass: EndClass; notes: string[]; d: Body } {
  const { tracker, issue } = s;
  const d = fieldsOf(event, 'deliver');
  // a hand-over before any review names its pull request in the event only
  s.pr ??= str(d.pr);
  const why = String(event.text ?? '');
  const notes: string[] = [];
  const staged = s.gates.stage(tracker, itemOf(s), 'handover');
  if (staged.result !== 'pass') notes.push(`stage not written: ${staged.reason}`);
  const planned = event.type === 'deliver.handover';
  const endClass = (str(d.class) ?? (planned ? 'owner-merges' : 'failed')) as EndClass;
  const { marker, body } = handoverNote({
    endClass,
    reason: why,
    planned,
    head: str(d.head) ?? 'none',
    urls: Array.isArray(d.pulls) ? d.pulls.map(String) : s.pr ? [s.pr] : [],
    risk: statedRisk(s, Number(d.number) || s.prNumber),
    executor: leafExecutor(issue),
  });
  try {
    tracker.commentOnce(itemOf(s), marker, body);
  } catch (error) {
    notes.push(`comment not written: ${String((error as Error)?.message ?? error).split('\n')[0]}`);
  }
  return { why, planned, endClass, notes, d };
}

/** The attention of a hand-over, after the task, as the loop writes it: an attention of a finished task would close with it. */
export function setAsideAttention(s: LeafState, reason: string): void {
  s.emit(
    'attention',
    {
      id: `aside-${s.issue}`,
      reason: 'deliver.set-aside',
      text: `#${s.issue} set aside: ${reason}`.slice(0, 1000),
      needsYou: true,
      links: s.pr ? [{ rel: 'pull-request', url: s.pr }] : [],
    },
    'warning',
  );
}
