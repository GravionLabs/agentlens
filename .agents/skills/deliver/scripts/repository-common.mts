// What the parts of the run of one repository share (run-repository.mts): the output, the commands, the clock of
// the tests, the phases of an issue and the fixed texts of the loop.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import type { Tier } from './resolve-model.mts';
import type { Pick } from './session-models.mts';
import type { Verdict } from './review.mts';
import type { Harness } from './harness.mts';

export type Session = {
  exit: number | null;
  turns: number;
  costUsd: number;
  peakContext: number;
  /** The loop killed the session at the session timeout. */
  timedOut?: boolean;
  /** The reason of a final `result: blocked <reason>` line of the session. */
  blocked?: string;
  model: string;
  tier: Tier;
  /** A review of a role `risk`: whether its tier came from the risk level or from the floor of the diff. */
  tierFrom?: Pick['tierFrom'];
  /** The effort passed to the harness; absent when none was. */
  effort?: string;
};
export type Retro = { url?: string; failed?: string };
export type Tone = 'ok' | 'bad' | 'warn' | 'info' | 'dim' | 'bold';

export const PHASES = ['implement', 'fix', 'review', 'checks', 'other'] as const;
export type Phase = (typeof PHASES)[number];
export type SessionRole = 'implement' | 'fix' | 'review';

/** The role of a worker of the leaf flow: `#<n> implement`, `#<n> fix <round>`, `#<n> review <round>`. */
export const roleOfWorker = (name: string, host: 'implementer' | 'reviewer'): SessionRole => {
  if (host === 'reviewer') return 'review';
  return /^#\d+ fix\b/.test(name) ? 'fix' : 'implement';
};

/**
 * The minutes per phase of an issue that took `minutes`: the sessions by role, the wait at the merge gate (`checks`),
 * the rest `other`. Whole minutes that add up to `minutes`: a sum above it is taken from the largest phase.
 */
export function phaseMinutes(
  minutes: number,
  parts: Partial<Record<Exclude<Phase, 'other'>, number>>,
): Record<Phase, number> {
  const phases = { implement: 0, fix: 0, review: 0, checks: 0, other: 0 } as Record<Phase, number>;
  for (const phase of PHASES.slice(0, 4))
    phases[phase] = Math.max(0, Math.round(parts[phase as 'implement'] ?? 0));
  let over = PHASES.slice(0, 4).reduce((sum, phase) => sum + phases[phase], 0) - minutes;
  while (over > 0) {
    const largest = PHASES.slice(0, 4).reduce((a, b) => (phases[b] > phases[a] ? b : a));
    phases[largest] -= 1;
    over -= 1;
  }
  phases.other = minutes - PHASES.slice(0, 4).reduce((sum, phase) => sum + phases[phase], 0);
  return phases;
}

export const run = (cmd: string, args: string[], cwd?: string): string =>
  execFileSync(cmd, args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
    maxBuffer: 256 * 1024 * 1024,
  }).trim();
export const attempt = (cmd: string, args: string[], cwd?: string): string | undefined => {
  try {
    return run(cmd, args, cwd);
  } catch {
    return undefined;
  }
};
// Tests only: the length of one second of waiting, so a test does not wait for real.
export const TICK_MS = Number(process.env.DELIVER_TICK_MS ?? 1000);
export const sleep = (seconds: number) =>
  new Promise((done) => setTimeout(done, seconds * TICK_MS));
// Tests only: the session timeout in milliseconds instead of --session-minutes.
export const SESSION_MS_OVERRIDE = Number(process.env.DELIVER_SESSION_MS) || undefined;
/** The message of a failed command: its stderr, else the error itself, first line only. */
export const firstLine = (error: unknown): string =>
  String((error as { stderr?: string }).stderr || (error as Error).message || error)
    .trim()
    .split('\n')[0];

// Output: the terminal gets color when it is a terminal, the log file (tail -f) unless NO_COLOR is set.
export const CODES: Record<Tone, string> = {
  ok: '32',
  bad: '31',
  warn: '33',
  info: '36',
  dim: '2',
  bold: '1',
};
export const paint = (line: string, tone: Tone | undefined, on: boolean) =>
  on && tone ? `\x1b[${CODES[tone]}m${line}\x1b[0m` : line;
export type Output = {
  say: (line: string, tone?: Tone) => void;
  /** `say` with the time of day in front. */
  log: (line: string, tone?: Tone) => void;
  /** From now on every line goes to this file too. */
  toFile: (file: string) => void;
};
export function createOutput(): Output {
  let logFile = '';
  const say = (line: string, tone?: Tone) => {
    console.log(paint(line, tone, Boolean(process.stdout.isTTY) && !process.env.NO_COLOR));
    if (logFile) appendFileSync(logFile, `${paint(line, tone, !process.env.NO_COLOR)}\n`);
  };
  const log = (line: string, tone?: Tone) =>
    say(`${new Date().toTimeString().slice(0, 8)} ${line}`, tone);
  return {
    say,
    log,
    toFile: (file) => {
      logFile = file;
    },
  };
}

// the retro session reads and writes one comment (through its script): it never pushes or changes issues and pull requests
export const RETRO_DENY = [
  'git push',
  'gh issue create',
  'gh issue edit',
  'gh issue close',
  'gh pr create',
  'gh pr edit',
  'gh pr merge',
  'gh pr close',
];
export const MORE_PULLS = 'more than one open pull request';

// Harness failures (exit ≠ 0, no pull request, no timeout kill): the waits of HARNESS_WAITS_MINUTES (gates/limits.mts,
// which bounds the restarts of the step flow by their number), the fourth in a row ends the run.
export const HARNESS_FAILED = 'harness failed';

export type Review = { round: number; verdict: Verdict['verdict'] | 'failed' };

/**
 * Tracker calls block the event loop: a stop request that came in meanwhile is only read in the poll phase.
 * A timer runs before the poll phase, and from a poll callback the check phase follows without a new poll:
 * two setImmediate turns always include one full poll.
 */
export async function seeStop(): Promise<void> {
  await new Promise((turn) => setImmediate(turn));
  await new Promise((turn) => setImmediate(turn));
}

// The triage of an attention case judges and changes nothing: the loop applies its result.
export const TRIAGE_DENY = [
  ...RETRO_DENY,
  'gh issue comment',
  'gh pr comment',
  'gh pr review',
  'gh label',
  'gh run rerun',
  'gh run cancel',
  'gh workflow run',
  'git commit',
];
// a hand-over of these reasons is the owner's (deliver-triage, Limits): the loop applies no other action than the
// prepared decision or a drafted follow-up, whatever the result says
export const OWNER_ONLY = ['deliver.protected-paths', 'deliver.merge-risk'];

/** The title of the run in OSC 7501. */
export const titleOf = (selection: { milestone?: string; feature?: string; issues?: string }) =>
  selection.milestone ??
  (selection.feature ? `feature #${selection.feature}` : `issues ${selection.issues}`);

export const RESULT_GRACE_MS = Number(process.env.DELIVER_RESULT_GRACE_MS ?? 30_000);

/** What one session is for: the implementer of the issue (a conflict repair), the retro or a triage of the run. */
export type Task = {
  /** The name of the step the session runs: the limits gate counts its second try. */
  step?: string;
  /** The slash command; the loop appends the issue file. */
  prompt: string;
  harness: Harness;
  model: string;
  /** The tier of the role for this session, also when a flag or setting names the model. */
  tier: Tier;
  tierFrom?: Pick['tierFrom'];
  effort?: string;
  /** Commands the session may not run (`HarnessInput.deny`). */
  deny?: string[];
  /** The file the session writes its answer to, and the variable that names it; an implementer writes none. */
  output?: {
    name: 'DELIVER_RETRO_FILE' | 'DELIVER_TRIAGE_FILE';
    file: string;
  };
  /** The name of the session in the log; default the issue, else `retro`. */
  label?: string;
  /** A failed session that left its work behind is no harness failure. */
  delivered(): boolean;
};
