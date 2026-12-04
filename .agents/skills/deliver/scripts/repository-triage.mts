// The sessions of a whole run of one repository (run-repository.mts): the triage of an attention case of an Objective
// run (#1127) and the retro of a delivered milestone. Each works in a worktree of its own at the base.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { retroMarker } from './gates/release-gate.mts';
import { promptPath } from './process.mts';
import {
  OWNER_ONLY,
  RETRO_DENY,
  type Retro,
  TRIAGE_DENY,
  attempt,
  firstLine,
  run,
} from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import { startSession } from './repository-sessions.mts';
import type { Item, Pull } from './tracker.mts';
import {
  ANSWER_MARKER,
  type Triage,
  type TriageCase,
  answerComment,
  caseKey,
  caseSlug,
  parseTriage,
  preparedText,
} from './triage.mts';

/**
 * The work of a session of the whole run in the worktree `name` at the base, removed after it. Never throws: a
 * failed git call or work is `failed(error)`.
 */
async function inWorktree<T>(
  r: RepositoryRun,
  name: string,
  work: (worktree: string) => Promise<T>,
  failed: (error: unknown) => T,
): Promise<T> {
  const { root } = r;
  const base = r.options.base;
  const worktree = r.worktree(name);
  const drop = () => attempt('git', ['worktree', 'remove', '--force', worktree], root);
  try {
    run('git', ['fetch', '--quiet', 'origin', base], root);
    drop();
    run('git', ['worktree', 'add', '--quiet', '--detach', worktree, `origin/${base}`], root);
    return await work(worktree);
  } catch (error) {
    return failed(error);
  } finally {
    drop();
  }
}

/**
 * The retro of the delivered milestone, one session in a worktree of its own: it posts its report as one comment
 * (on the Feature, else on `release`) and writes the URL to its output file. Never throws: a retro that fails is
 * reported and changes nothing else.
 */
export async function retro(
  r: RepositoryRun,
  milestone: string,
  release: Pull | undefined,
): Promise<Retro> {
  const { review, retro: settings, models } = r.options;
  const file = path.join(r.runDir, 'retro.result.json');
  const name = /\s/.test(milestone) ? JSON.stringify(milestone) : milestone;
  const work = async (worktree: string): Promise<Retro> => {
    r.log(`retro of ${milestone} (${review.harnessName}, ${settings.model})`, 'info');
    const session = await startSession(r, undefined, worktree, path.join(r.runDir, 'retro.jsonl'), {
      prompt: `/retro --milestone ${name} --post${release ? ` --release-pr ${release.url}` : ''}`,
      harness: review.harness,
      model: settings.model,
      tier: models.retro.tier,
      effort: review.effort,
      deny: RETRO_DENY,
      output: { name: 'DELIVER_RETRO_FILE', file },
      delivered: () => existsSync(file),
    });
    if (r.signal.stopped) return {};
    if (session.timedOut) return { failed: 'session timeout' };
    if (session.exit !== 0) return { failed: `session failed (exit ${session.exit})` };
    const url = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8'))?.url : undefined;
    if (typeof url !== 'string' || !r.tracker.isRetroComment(url, retroMarker(milestone)))
      return { failed: 'no retro comment' };
    return { url };
  };
  return inWorktree(r, 'retro', work, (error) => ({ failed: firstLine(error) }));
}

/** Judges the case in a session of its own and applies its result. `item`: the issue of the case. */
export async function triage(r: RepositoryRun, kase: TriageCase, item?: Item): Promise<void> {
  const shared = r.options.triage;
  if (!shared || r.signal.stopped) return;
  const key = caseKey(kase);
  if (shared.seen.has(key)) return;
  shared.seen.add(key);
  const { tracker, runDir } = r;
  const { review, models } = r.options;
  const slug = caseSlug(kase);
  const label = caseLabel(r, kase);
  const fields = {
    repo: tracker.repo,
    case: kase.kind,
    ...(kase.issue !== undefined && { issue: kase.issue }),
    ...(kase.pr && { pr: kase.pr }),
    ...(kase.milestone && { milestone: kase.milestone }),
  };
  const caseFile = path.join(runDir, `${slug}.case.json`);
  const resultFile = path.join(runDir, `${slug}.result.json`);
  writeFileSync(caseFile, `${JSON.stringify(kase, null, 2)}\n`);
  r.emit('deliver.triage.started', { deliver: fields }, 'info');
  r.log(
    `${label} triage of the ${kase.kind} case (${review.harnessName}, ${models.triage.model})`,
    'info',
  );
  const work = async (worktree: string): Promise<{ content?: string; failed?: string }> => {
    const session = await startSession(r, undefined, worktree, path.join(runDir, `${slug}.jsonl`), {
      prompt: `/deliver-triage --case ${promptPath(caseFile)} --result ${promptPath(resultFile)}`,
      label: `${label} triage`,
      harness: review.harness,
      model: models.triage.model,
      tier: models.triage.tier,
      effort: review.effort,
      deny: TRIAGE_DENY,
      output: { name: 'DELIVER_TRIAGE_FILE', file: resultFile },
      delivered: () => existsSync(resultFile),
    });
    if (session.timedOut) return { failed: 'session timeout' };
    if (session.exit !== 0) return { failed: `session failed (exit ${session.exit})` };
    return existsSync(resultFile) ? { content: readFileSync(resultFile, 'utf8') } : {};
  };
  const { content, failed } = await inWorktree(r, slug, work, (error) => ({
    failed: firstLine(error),
  }));
  // a stop ends the run: the case is judged again by the next run
  if (r.signal.stopped) return;
  const judged: Triage = failed
    ? { action: 'needs-owner', reason: `triage failed: ${failed}`, options: [owns] }
    : parseTriage(content);
  const result = await applyTriage(r, item, label, refused(r, kase, item, judged));
  const text = preparedText(kase, result);
  if (text) {
    const file = path.join(runDir, `${slug}.md`);
    writeFileSync(file, text);
    r.triageNeeds.push(
      result.action === 'draft-issue'
        ? `${label} follow-up drafted: ${result.title} (${file})`
        : `${label} decide: ${(result as Extract<Triage, { action: 'needs-owner' }>).reason} (${file})`,
    );
  }
  r.log(`${label} triage: ${result.action}`, text ? 'warn' : 'ok');
  r.emit(
    'deliver.triage.done',
    { deliver: { ...fields, action: result.action } },
    text ? 'warning' : 'success',
  );
}

const owns = 'Decide the case yourself';
const owner = (reason: string): Triage => ({ action: 'needs-owner', reason, options: [owns] });

/** The name of a case in the log: its issue, its milestone, else the base. */
const caseLabel = (r: RepositoryRun, kase: TriageCase): string =>
  kase.issue ? `#${kase.issue}` : kase.milestone ? `milestone ${kase.milestone}` : r.options.base;

/** A result the case does not allow goes to the owner instead. */
function refused(
  r: RepositoryRun,
  kase: TriageCase,
  item: Item | undefined,
  result: Triage,
): Triage {
  if (OWNER_ONLY.includes(kase.reason) && result.action !== 'draft-issue')
    result =
      result.action === 'needs-owner'
        ? result
        : owner(`${result.action} refused: the case is the owner's (${kase.reason})`);
  if (result.action === 'answer' && (kase.kind !== 'needs-decision' || !item))
    result = owner('answer refused: only a needs-decision of an issue is answered');
  if (result.action === 'drop' && !item) result = owner('drop refused: the case names no issue');
  if (
    result.action === 'rerun-ci' &&
    r.options.triage!.reruns.has(`${r.tracker.repo}:${result.job}`)
  )
    result = owner(`rerun-ci refused: job ${result.job} was re-run in this run already`);
  return result;
}

/** Applies `answer`, `drop` and `rerun-ci`; a failed call goes to the owner. The others are prepared texts. */
async function applyTriage(
  r: RepositoryRun,
  item: Item | undefined,
  label: string,
  result: Triage,
): Promise<Triage> {
  const { tracker } = r;
  const resolved = () => {
    if (item) r.emit('attention.resolved', { id: `aside-${item.id}` }, 'neutral');
  };
  try {
    if (result.action === 'answer' && item) {
      tracker.commentOnce(item, ANSWER_MARKER, answerComment(result));
      tracker.removeLabel(item, 'needs-decision');
      r.aside.set(
        item.id,
        'needs-decision answered by the triage, label removed: the next run starts it',
      );
      r.triaged.push(`#${item.id} answered: needs-decision removed`);
      resolved();
    } else if (result.action === 'drop' && item) {
      r.aside.delete(item.id);
      r.handedOver.delete(item.id);
      r.handedPulls.delete(item.id);
      r.dropped.add(item.id);
      r.triaged.push(`#${item.id} dropped from the run: ${result.reason}`);
      resolved();
    } else if (result.action === 'rerun-ci') {
      r.options.triage!.reruns.add(`${tracker.repo}:${result.job}`);
      tracker.rerunJob(result.job, await r.actEnv());
      r.triaged.push(`${label} CI job ${result.job} re-run: ${result.reason}`);
    }
  } catch (error) {
    return owner(`${result.action} not applied: ${firstLine(error)}`);
  }
  return result;
}
