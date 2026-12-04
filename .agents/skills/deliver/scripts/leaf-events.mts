// The events of the leaf flow (leaf.mts): how they are read and written, and what they say about a worker or a task.
import { execFileSync } from 'node:child_process';
import { appendFileSync, mkdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import type { Tone } from './events.mts';
import { readRunEvents, type RunEvent } from './gates/limits.mts';
import type { EndClass } from './handover.mts';
import type {
  Action,
  Body,
  EventView,
  LeafInput,
  LeftOpen,
  OpenWorker,
  Report,
} from './leaf-types.mts';
import { WORKER_STEP } from './leaf-types.mts';
import { writeReport } from './run-report.mts';
import { sessionOf } from './worker-record.mts';

/** Worker text in a reason: one line, no code span or marker, quoted, at most 300 characters. */
export const quoted = (text: string): string => {
  const line = text
    .replace(/[\u0000-\u001f\u007f-\u009f`<>]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  return JSON.stringify(line.length > 300 ? `${line.slice(0, 300)}…` : line);
};
export const fieldsOf = (event: RunEvent | undefined, key: string): Body =>
  (event?.[key] && typeof event[key] === 'object' ? event[key] : {}) as Body;
export const stepName = (event: RunEvent): string => String(fieldsOf(event, 'step').name ?? '');
export const seqOf = (event: RunEvent | undefined): number => Number(event?.seq) || 0;
export const str = (value: unknown): string | undefined =>
  typeof value === 'string' && value !== '' ? value : undefined;

export const readIfThere = (file: string): string | undefined => {
  try {
    return readFileSync(file, 'utf8');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined;
    throw error;
  }
};

/**
 * What the events of a run say about the worker of `issue`, as `leafStep` reads them; `undefined` when it is at none (no
 * step, a finished step or task). The leaf driver of several leaves routes and waits by it.
 */
export function openWorker(events: RunEvent[], issue: number): OpenWorker | undefined {
  const own = events.filter((event) => event.task === `issue-${issue}`);
  const started = own
    .filter((event) => event.type === 'step.started' && WORKER_STEP.test(stepName(event)))
    .at(-1);
  if (!started) return undefined;
  const ended = own.filter((event) => event.type === 'task.finished').at(-1);
  if (seqOf(ended) > seqOf(started)) return undefined;
  const step = stepName(started);
  const after = (event: RunEvent) => seqOf(event) > seqOf(started);
  if (own.some((e) => e.type === 'step.finished' && stepName(e) === step && after(e)))
    return undefined;
  const name = workerName(issue, started);
  const worker = events.find((event) => {
    const d = fieldsOf(event, 'deliver');
    return event.type === 'deliver.worker' && d.issue === issue && d.step === step && after(event);
  });
  if (!worker) return { name };
  return {
    name,
    handle: String(fieldsOf(worker, 'deliver').handle),
    since: Date.parse(String(worker.ts ?? '')) || 0,
  };
}

/** Whether the merge step of `issue` has begun and not ended: no worker step, merge end or task end follows it. */
export function isMerging(events: RunEvent[], issue: number): boolean {
  const last = events
    .filter((event) => event.task === `issue-${issue}`)
    .filter(
      (event) =>
        event.type === 'task.finished' ||
        stepName(event) === 'merge' ||
        (event.type === 'step.started' && WORKER_STEP.test(stepName(event))),
    )
    .at(-1);
  return last?.type === 'step.started' && stepName(last) === 'merge';
}

/** `<type>/<nr>-<slug>` of a PBI or Bug: the Conventional Commit type of its title, else `feat` or `fix`. */
export function branchOf(issue: { number: number; title: string }, level: string): string {
  const title = issue.title.replace(/^\[[a-z]+\]\s*/i, '');
  const type =
    /^([a-z]+)(\([^)]*\))?!?:/i.exec(title)?.[1]?.toLowerCase() ??
    (level === 'bug' ? 'fix' : 'feat');
  const slug = title
    .replace(/^[a-z]+(\([^)]*\))?!?:\s*/i, '')
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-/, '')
    .slice(0, 40)
    .replace(/-$/, '');
  return `${type}/${issue.number}-${slug || 'issue'}`;
}

/** The run folder of the caller: `<git-common-dir>/deliver/<run>`, outside every worktree. */
export function runFolder(cwd: string, run: string): string {
  const common = execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();
  return path.join(common, 'deliver', run);
}

/**
 * The writer of the run file; it continues `seq` after the events already there. A failed write throws: events are
 * the state. A torn last line (a writer that died mid-line) is closed first, so it never swallows the next event.
 * Another writer of the same file (the loop around a driver, #1194) may append in between: whenever the file grew
 * since the last write of this one, `seq` continues after the events it holds now.
 */
export function eventWriter(dir: string, run: string, known: RunEvent[], now: () => number) {
  let seq = known.reduce((max, event) => Math.max(max, seqOf(event)), 0);
  mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${run}.jsonl`);
  const sizeOf = () => {
    try {
      return statSync(file).size;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return 0;
      throw error;
    }
  };
  let seen: number | undefined;
  return (type: string, body: Body = {}, tone = 'neutral') => {
    if (sizeOf() !== seen) {
      const text = readIfThere(file);
      if (text && !text.endsWith('\n')) appendFileSync(file, '\n');
      for (const line of (text ?? '').split('\n')) {
        try {
          seq = Math.max(seq, seqOf(JSON.parse(line) as RunEvent));
        } catch {
          // a torn or foreign line holds no seq
        }
      }
    }
    seq += 1;
    const event = { v: 1, seq, ts: new Date(now()).toISOString(), run, type, tone, ...body };
    appendFileSync(file, `${JSON.stringify(event)}\n`);
    seen = sizeOf();
    known.push(event);
  };
}

/**
 * The writer over a view: what it wrote is read back. The run is the caller's, so its `run.*` events are dropped; any
 * other event that is not there afterwards was not written, which throws as in `eventWriter`.
 */
export function viewWriter(view: EventView, known: RunEvent[]) {
  return (type: string, body: Body = {}, tone = 'neutral') => {
    const before = known.length;
    view.emit(type, body, tone as Tone);
    known.splice(0, known.length, ...view.read());
    if (!type.startsWith('run.') && known.length === before)
      throw new Error(`event ${type} not written`);
  };
}

/**
 * The worker name of a step: `#<n> implement`, `#<n> review <round>`, `#<n> fix <round>` (ADR 0025 of poimen), with
 * ` try <k>` for the k-th start of the same step.
 */
export function workerName(issue: number, started: RunEvent): string {
  const attempt = Number(fieldsOf(started, 'deliver').attempt) || 1;
  return `#${issue} ${stepName(started).replace('-', ' ')}${attempt > 1 ? ` try ${attempt}` : ''}`;
}

/** The workers of the run whose terminal was not closed: `deliver.worker` without a `deliver.closed` of its handle. */
export function leftOpen(events: RunEvent[], repo?: string, issue?: number): LeftOpen[] {
  const closed = new Set(
    events
      .filter((event) => event.type === 'deliver.closed')
      .map((event) => String(fieldsOf(event, 'deliver').handle)),
  );
  return events.flatMap((event) => {
    const d = fieldsOf(event, 'deliver');
    if (event.type !== 'deliver.worker' || closed.has(String(d.handle))) return [];
    if (issue !== undefined && d.issue !== issue) return [];
    if (repo !== undefined && (d.repo ?? repo) !== repo) return [];
    const name = str(d.name) ?? `#${String(d.issue)} ${String(d.step).replace('-', ' ')}`;
    return [{ issue: Number(d.issue), name, handle: String(d.handle) }];
  });
}

/** The report of a finished task, from its `task.finished`. */
export function reportOf(issue: number, finished: RunEvent): Report {
  const d = fieldsOf(finished, 'deliver');
  return {
    issue,
    outcome: finished.outcome === 'succeeded' ? 'merged' : 'ended',
    reason: String(finished.text ?? ''),
    ...(str(d.class) && { class: d.class as EndClass }),
    ...(str(d.next) && { next: str(d.next) }),
    ...(str(d.pr) && { pr: str(d.pr) }),
    ...(str(d.gate) && { gate: str(d.gate) }),
    ...(str(d.result) && { result: str(d.result) }),
    ...(str(d.backmerge) && { backmerge: str(d.backmerge) }),
  };
}

/**
 * Closes the run with `run.finished`, once: the outcome, and the caller's own session id and usage when the caller named
 * them (`lead`, #1365). A run that finished already is left as it is. Then writes `report.md` of the run (#1367) and
 * returns its path; a report that cannot be written is no failure of the run: `undefined`.
 */
export function finishRun(
  input: Pick<LeafInput, 'events' | 'run' | 'now' | 'lead' | 'report'>,
  succeeded: boolean,
  text: string,
): string | undefined {
  const events = readRunEvents(input.events!, input.run) ?? [];
  if (!events.some((event) => event.type === 'run.finished'))
    writeFinished(input, events, succeeded, text);
  // `report.md` only with `--report` (#1456)
  if (!input.report) return undefined;
  try {
    return writeReport(input.events!, input.run);
  } catch {
    return undefined;
  }
}

export function writeFinished(
  input: Pick<LeafInput, 'events' | 'run' | 'now' | 'lead'>,
  events: RunEvent[],
  succeeded: boolean,
  text: string,
): void {
  const now = input.now ?? Date.now;
  const lead = sessionOf(input.lead);
  eventWriter(
    input.events!,
    input.run,
    events,
    now,
  )(
    'run.finished',
    {
      outcome: succeeded ? 'succeeded' : 'failed',
      ...(!succeeded && { reason: 'deliver.incomplete' }),
      text: text.slice(0, 300),
      ...(lead && { deliver: { lead } }),
    },
    succeeded ? 'success' : 'warning',
  );
}

/**
 * What follows a step: a succeeded worker whose report the call read and whose step is over is named in `close` (and
 * recorded once as `deliver.closed`), unless the leaf ends without a merge; an end names the workers left open and, for
 * a run of its own, closes the run.
 */
export function closeWorkers(input: LeafInput, action: Action): Action {
  const { issue, run, result, tracker } = input;
  const repo = tracker.repo;
  const now = input.now ?? Date.now;
  const events = input.view ? input.view.read() : (readRunEvents(input.events!, run) ?? []);
  const handled = result?.state === 'done' ? result.handle : undefined;
  const worker =
    handled === undefined
      ? undefined
      : events.find((event) => {
          const d = fieldsOf(event, 'deliver');
          return (
            event.type === 'deliver.worker' &&
            d.handle === handled &&
            d.issue === issue &&
            (d.repo ?? repo) === repo
          );
        });
  const over =
    worker !== undefined &&
    events.some(
      (event) =>
        event.type === 'step.finished' &&
        event.task === `issue-${issue}` &&
        stepName(event) === fieldsOf(worker, 'deliver').step &&
        seqOf(event) > seqOf(worker),
    );
  const kept = action.do === 'end' && action.report.outcome !== 'merged';
  if (over && !kept) {
    const emit = input.view
      ? viewWriter(input.view, events)
      : eventWriter(input.events!, run, events, now);
    if (
      !events.some(
        (event) => event.type === 'deliver.closed' && fieldsOf(event, 'deliver').handle === handled,
      )
    ) {
      const { repo: _repo, ...d } = fieldsOf(worker, 'deliver');
      emit('deliver.closed', { deliver: { ...d, repo } });
    }
    action.close = [handled!];
  }
  if (action.do === 'end') {
    const open = leftOpen(events, repo, issue).filter((w) => w.handle !== action.close?.[0]);
    if (open.length > 0) action.report = { ...action.report, open };
    // a run of its own ends with its leaf
    if (input.progress) {
      const runReport = finishRun(input, action.report.outcome === 'merged', action.report.reason);
      if (runReport) action.report = { ...action.report, runReport };
    }
  }
  return action;
}
