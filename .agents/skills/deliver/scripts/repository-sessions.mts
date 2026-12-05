// The sessions the loop starts itself (run-repository.mts): the repair of a conflict of a handed-over pull request,
// the retro and a triage. Each is one process of the harness in a slot of the run; the leaf flow starts its workers
// through the leaf driver instead (repository-drive.mts).
import { createWriteStream, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { mergedMeanwhile } from './gates/merged-meanwhile.mts';
import { killTree, launch, promptPath } from './process.mts';
import { createScratch } from './scratch.mts';
import {
  HARNESS_FAILED,
  RESULT_GRACE_MS,
  SESSION_MS_OVERRIDE,
  type Session,
  type Task,
  firstLine,
} from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import { finishedResult, noteBlocked, plainLine, render } from './repository-stream.mts';
import type { Gate, Item, Pull } from './tracker.mts';

/** A session that never ran: stopped before it started. */
const notStarted = (task: Task): Session => ({
  exit: null,
  turns: 0,
  costUsd: 0,
  peakContext: 0,
  model: task.model,
  tier: task.tier,
  ...(task.tierFrom && { tierFrom: task.tierFrom }),
});

/** The implementer session; `reviewFile` is the verdict whose findings it fixes. */
export const implementer = (r: RepositoryRun, item: Item, reviewFile?: string): Task => ({
  prompt: `/deliver ${item.id} --base ${r.options.base}${reviewFile ? ` --review-file ${promptPath(reviewFile)}` : ''}`,
  harness: r.options.harness,
  ...r.picked(item, r.options.models.implement(item.body)),
  // a pull request means the session did its work: the normal rules for a failed session apply
  delivered: () => Boolean(r.tracker.pullOf(item)),
});

/**
 * The argument that names what was merged into the base since the fork point of the worktree, empty when nothing
 * was (ADR 0012, Parallelism). A list that cannot be made is logged: the session starts without it.
 */
function mergedSince(r: RepositoryRun, item: Item, workspace: string): string {
  try {
    const gate = mergedMeanwhile({
      workspace,
      base: r.options.base,
      issue: item.id,
      runDir: r.runDir,
    });
    const { file } = gate.evidence;
    if (gate.result !== 'pass') r.log(`#${item.id} merged-meanwhile: ${gate.reason}`, 'warn');
    else if (typeof file === 'string') return ` --merged-meanwhile-file ${promptPath(file)}`;
  } catch (error) {
    r.log(`#${item.id} merged-meanwhile: ${firstLine(error)}`, 'warn');
  }
  return '';
}

/** `item`: the issue of the session; undefined for a session of the whole run (the retro). */
export async function startSession(
  r: RepositoryRun,
  item: Item | undefined,
  cwd: string,
  file: string,
  task: Task,
): Promise<Session> {
  const label = task.label ?? (item ? `#${item.id}` : 'retro');
  let prompt = task.prompt;
  if (item) {
    // the session works from this text, not from what the tracker shows when it runs
    const issueFile = path.join(r.runDir, `${item.id}.issue.md`);
    writeFileSync(issueFile, `# ${item.title}\n\n${item.url}\n\n${item.body}\n`);
    prompt += ` --issue-file ${promptPath(issueFile)}`;
  }
  // waits for a free slot: at most `parallel` sessions run at once, the slot is freed when the process ended
  const free = await r.slots.acquire();
  try {
    // stopped while it waited: no session starts
    if (r.signal.stopped) return notStarted(task);
    // an implementer session; read now, as the base may have moved while it waited for its slot
    if (item && !task.output) prompt += mergedSince(r, item, cwd);
    return await launchSession(r, label, prompt, cwd, file, task);
  } finally {
    free();
  }
}

/** One process of the harness, from its start to its end. */
async function launchSession(
  r: RepositoryRun,
  label: string,
  prompt: string,
  cwd: string,
  file: string,
  task: Task,
): Promise<Session> {
  const { model, effort, deny } = task;
  const override = r.options.harnessOverride;
  const argv = override
    ? [...override, prompt]
    : task.harness.command({ prompt, model, effort, deny });
  const env = await r.sessionEnv();
  // a stop that came in during the mint: no process is started, nothing would end it
  if (r.signal.stopped) return notStarted(task);
  if (task.output) env[task.output.name] = task.output.file;
  // the temp dir of this session alone, gone with it
  const scratch = createScratch();
  Object.assign(env, scratch.env);
  const cleared = () => {
    const failed = scratch.remove();
    if (failed) r.log(`${label} scratch directory not removed: ${failed}`, 'warn');
  };
  // the answer of an earlier session is not the answer of this one
  if (task.output) rmSync(task.output.file, { force: true });
  const session: Session = { ...notStarted(task), ...(effort && { effort }) };
  const out = createWriteStream(file);
  return new Promise((done) => {
    let child: ReturnType<typeof launch>;
    try {
      child = launch(argv, { cwd, stdio: ['ignore', 'pipe', 'inherit'], env });
    } catch (error) {
      cleared();
      throw error;
    }
    scratch.started(child.pid);
    const timer = setTimeout(
      () => {
        session.timedOut = true;
        killTree(child);
      },
      SESSION_MS_OVERRIDE ?? r.options.sessionMinutes * 60_000,
    );
    const unlist = r.signal.enlist(() => killTree(child));
    // a session that scheduled a wakeup prints its final result and then stays alive until the wakeup fires:
    // once the final `result:` line is in and nothing follows for a moment, the loop ends the process itself
    let grace: ReturnType<typeof setTimeout> | undefined;
    let finished = false;
    createInterface({ input: child.stdout! }).on('line', (line) => {
      out.write(`${line}\n`);
      clearTimeout(grace);
      if (finishedResult(line)) {
        grace = setTimeout(() => {
          finished = true;
          r.log(`${label} session printed its result and stays alive: ended by the loop`, 'dim');
          killTree(child);
        }, RESULT_GRACE_MS);
      }
      if (task.harness.claudeStream) render(r.say, line, session);
      else {
        // no stream format: the plain lines of the harness, without color codes and empty lines
        const plain = plainLine(line);
        if (plain) {
          noteBlocked(plain, session);
          r.say(`  ${plain}`);
        }
      }
    });
    child.on('error', (error) => r.log(`${label} session: ${error.message}`, 'bad'));
    child.on('close', (code) => {
      clearTimeout(timer);
      clearTimeout(grace);
      unlist();
      out.end();
      cleared();
      session.exit = finished ? 0 : code;
      done(session);
    });
  });
}

/**
 * Starts sessions for the item until one ends normally. Returns a reason when the item is to be set aside. A session
 * timeout gets one more session per step (limits gate, `retry`), the second sets the PBI aside.
 */
async function runSession(
  r: RepositoryRun,
  item: Item,
  worktree: string,
  sessions: Session[],
  task: Task,
): Promise<{ session: Session; reason?: string }> {
  for (;;) {
    const file = path.join(r.runDir, `${item.id}-${sessions.length + 1}.jsonl`);
    const session = await startSession(r, item, worktree, file, task);
    sessions.push(session);
    if (r.signal.stopped) return { session };
    if (session.timedOut) {
      const step = task.step ?? 'implement';
      const gate = r.allowed(item, 'retry', step);
      if (gate.result !== 'pass') return { session, reason: 'session timeout' };
      r.log(
        `#${item.id} session timeout (${r.options.sessionMinutes} min), one more session`,
        'warn',
      );
      r.counted(item, 'retry', step, 'one more session after a session timeout');
      continue;
    }
    if (session.exit === 0) {
      r.harnessWorked();
      return { session };
    }
    if (task.delivered()) return { session };
    if (await r.harnessFailed(item.id, session.exit, 'then a fresh session'))
      return { session, reason: HARNESS_FAILED };
    if (r.signal.stopped) return { session };
  }
}

/**
 * Returns nothing when the gate of the pull request is no conflict (or it was tried in this run), else one line:
 * `conflict repaired` or `conflict not repaired: <why>` after one session (`/deliver <nr>` merges the base in).
 * A pull request that conflicts gets one repair session per run, a fix round (limits gate, `fix`), never a merge of
 * a handed-over one by the loop.
 */
export async function repairConflict(
  r: RepositoryRun,
  item: Item,
  pull: Pull,
  worktree: string,
  sessions: Session[],
): Promise<string | undefined> {
  const gate = r.allowed(item, 'fix');
  if (r.signal.stopped || r.repairTried.has(item.id) || gate.result !== 'pass') return undefined;
  const read = (): Gate | undefined => {
    try {
      return r.tracker.gate(pull);
    } catch {
      // a failing read is no verdict: no session
      return undefined;
    }
  };
  if (read()?.state !== 'conflict') return undefined;
  r.log(`#${item.id} ${pull.url} has a conflict, one repair session`, 'warn');
  r.repairTried.add(item.id);
  const fix = Number(gate.evidence.count) + 1;
  r.counted(item, 'fix', `fix-${fix}`, `${pull.url} has a conflict, one repair session`, fix);
  r.mark(item, 'goes-on');
  const task = { ...implementer(r, item), step: `fix-${fix}` };
  const ran = await runSession(r, item, worktree, sessions, task);
  if (r.signal.stopped) return undefined;
  if (ran.reason) return `conflict not repaired: ${ran.reason}`;
  if (ran.session.exit !== 0)
    return `conflict not repaired: session failed (exit ${ran.session.exit})`;
  const after = read();
  if (after?.state === 'conflict') return `conflict not repaired: ${after.detail}`;
  return 'conflict repaired';
}
