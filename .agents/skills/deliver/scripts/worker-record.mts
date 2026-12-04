// What a run records about a session (#1365): the harness, the model, the session id, the start and end time and,
// when the host or agentlens measured it, the token usage. The records are data for the run report (flow and cost)
// and for `retro --run`: a value the host did not give is left out, never guessed. Every value comes from the host's
// outcome of a verb, so it is data, not instructions: a text is cut to one short line, a number must be finite.

/** A number and where it comes from: counted by the harness or agentlens (`measured`) or worked out (`estimated`). */
export type Measured = { value: number; basis: 'measured' | 'estimated' };

/** The usage of one session; a field the host did not report is absent. `cache` counts read and written tokens. */
export type Usage = {
  input?: Measured;
  output?: Measured;
  cache?: Measured;
  /** The cost in US dollars. */
  cost?: Measured;
  /** The peak use of the context window, in tokens (of the caller). */
  context?: Measured;
};

/** What a host knows about a session of its own: the caller's, given by `step.mts --lead <file>`. */
export type SessionInfo = {
  harness?: string;
  model?: string;
  session?: string;
  usage?: Usage;
};

/** What the record of a worker step holds (`deliver.worker` of its `step.finished`). */
export type WorkerRecord = {
  harness: string;
  model?: string;
  session?: string;
  started: string;
  ended: string;
  seconds: number;
  usage?: Usage;
};

const USAGE_FIELDS = ['input', 'output', 'cache', 'cost', 'context'] as const;

/** One short line of text from a host, or nothing. */
export function plain(value: unknown, max = 200): string | undefined {
  if (typeof value !== 'string') return undefined;
  const text = value
    .replace(/[\u0000-\u001f\u007f-\u009f`<>]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, max);
  return text || undefined;
}

/** The usage a host reported, without every field that is no number of at least 0 or has no basis; none: `undefined`. */
export function usageOf(value: unknown): Usage | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const kept: Usage = {};
  for (const field of USAGE_FIELDS) {
    const entry = (value as Record<string, unknown>)[field] as Partial<Measured> | undefined;
    if (
      entry &&
      typeof entry === 'object' &&
      typeof entry.value === 'number' &&
      Number.isFinite(entry.value) &&
      entry.value >= 0 &&
      (entry.basis === 'measured' || entry.basis === 'estimated')
    )
      kept[field] = { value: entry.value, basis: entry.basis };
  }
  return Object.keys(kept).length > 0 ? kept : undefined;
}

/** A session of the host, cleaned: only what it is is kept. */
export function sessionOf(value: unknown): SessionInfo | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const given = value as Record<string, unknown>;
  const info: SessionInfo = {
    ...(plain(given.harness) && { harness: plain(given.harness) }),
    ...(plain(given.model) && { model: plain(given.model) }),
    ...(plain(given.session) && { session: plain(given.session) }),
    ...(usageOf(given.usage) && { usage: usageOf(given.usage) }),
  };
  return Object.keys(info).length > 0 ? info : undefined;
}

/**
 * The record of a worker step: the harness and the model of the step (the host's own word wins), the session id, the
 * time from the worker's start to its end and the usage; `started` and `ended` are clock times in milliseconds.
 */
export function workerRecord(input: {
  harness: string;
  model?: unknown;
  session?: unknown;
  usage?: unknown;
  started: number;
  ended: number;
}): WorkerRecord {
  const started = Math.min(input.started, input.ended);
  const model = plain(input.model);
  const session = plain(input.session);
  const usage = usageOf(input.usage);
  return {
    harness: plain(input.harness) ?? input.harness,
    ...(model && { model }),
    ...(session && { session }),
    started: new Date(started).toISOString(),
    ended: new Date(input.ended).toISOString(),
    seconds: Math.round((input.ended - started) / 1000),
    ...(usage && { usage }),
  };
}
