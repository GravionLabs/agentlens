// The line of an item in results.jsonl of the run of one repository (run-repository.mts): outcome, minutes per phase,
// review rounds and sessions. `retro` reads them.
import { appendFileSync } from 'node:fs';
import path from 'node:path';
import { readRunEvents } from './gates/limits.mts';
import type { processHost } from './process-host.mts';
import { PHASES, type Review, phaseMinutes, roleOfWorker } from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import type { Item, Pull } from './tracker.mts';

/** The line of the item in results.jsonl: outcome, minutes per phase, review rounds and sessions (retro reads them). */
export function writeResult(
  r: RepositoryRun,
  item: Item,
  host: ReturnType<typeof processHost>,
  end: { started: number; checksMs: number; reason?: string; pull?: Pull },
): void {
  const { reason } = end;
  const hostSessions = host.sessions();
  const sessionMs = (s: { startedAt: number; endedAt?: number }) =>
    Math.max(0, (s.endedAt ?? Date.now()) - s.startedAt);
  const minutes = Math.round((Date.now() - end.started) / 60_000);
  const byRole: Partial<Record<'implement' | 'fix' | 'review', number>> = {};
  for (const s of hostSessions) {
    const role = roleOfWorker(s.name, s.role);
    byRole[role] = (byRole[role] ?? 0) + sessionMs(s) / 60_000;
  }
  const phases = phaseMinutes(minutes, { ...byRole, checks: end.checksMs / 60_000 });
  for (const phase of PHASES) r.phaseTotals[phase] += phases[phase];
  const { review, models } = r.options;
  appendFileSync(
    path.join(r.runDir, 'results.jsonl'),
    `${JSON.stringify({
      issue: item.id,
      title: item.title,
      risk: r.risks.get(item.id),
      outcome: !reason ? 'merged' : reason === 'stopped' ? 'stopped' : 'aside',
      reason,
      pr: end.pull?.url,
      minutes,
      phases,
      reviews: reviewsOf(r, item),
      sessions: hostSessions.map((session) => {
        const { role, model, effort, tier, tierFrom, exit } = session;
        // the loop passes the review effort itself, the step script the implementer's
        const passed = role === 'reviewer' ? review.effort : effort;
        return {
          role: roleOfWorker(session.name, role),
          minutes: Math.round(sessionMs(session) / 60_000),
          model,
          // the step script names the tier of a review only
          ...(role === 'reviewer' ? tier && { tier } : { tier: models.implement(item.body).tier }),
          ...(tierFrom && { tierFrom }),
          ...(passed && { effort: passed }),
          exit,
        };
      }),
    })}\n`,
  );
}

/** The rounds the step script finished, for the results (retro counts them). */
function reviewsOf(r: RepositoryRun, item: Item): Review[] {
  const task = `issue-${item.id}`;
  const unit = r.options.unit;
  return (readRunEvents(r.eventDir!, r.eventRun) ?? []).flatMap((event) => {
    const mine = unit ? `${unit.repo}:${task}` : task;
    if (event.type !== 'step.finished' || event.task !== mine) return [];
    const text = String((event.step as { text?: unknown } | undefined)?.text);
    const found = /^review round (\d+): (approve|changes|failed)$/.exec(text);
    return found ? [{ round: Number(found[1]), verdict: found[2] as Review['verdict'] }] : [];
  });
}
