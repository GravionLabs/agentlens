// The review rounds of the leaf flow (leaf.mts): the model of a reviewer, its Feature file, the start of a round and
// what a verdict leaves on the pull request and the issue. Every end of a task is in leaf.mts.
import path from 'node:path';
import { rmSync } from 'node:fs';
import { reviewRound, type RunEvent } from './gates/limits.mts';
import type { GateResult } from './gates/result.mts';
import { leafExecutor, reviewComment, reviewNote } from './handover.mts';
import { fieldsOf } from './leaf-events.mts';
import type { Body } from './leaf-types.mts';
import { type LeafState, type StepAt, itemOf } from './leaf-state.mts';
import type { HarnessName } from './resolve-model.mts';
import { protectedListAt, reviewFloor } from './review-floor.mts';
import { type Verdict, judgeRisk, reviewSettings, writeFeatureFile } from './review.mts';
import { sessionModels } from './session-models.mts';
import type { Pull, Tracker } from './tracker.mts';

/**
 * The Feature file of a review attempt of the step `name` (`writeFeatureFile`, the text of the loop). A failed read is
 * a failed review attempt, as in the loop: it is read once more while the step has its second try (`spent`: the
 * attempt about to start is that try already).
 */
export function readFeature(
  s: LeafState,
  name: string,
  spent: boolean,
): { file?: string; retried: boolean } | { problem: string } {
  const { all, issue, repo } = s;
  for (let retried = false; ; retried = true) {
    try {
      return { file: writeFeatureFile(s.tracker, itemOf(s), s.runDir), retried };
    } catch (error) {
      const more =
        !spent &&
        !retried &&
        s.gates.limits({ events: all, issue, kind: 'retry', repo, step: name }).result === 'pass';
      if (!more) return { problem: String((error as Error)?.message ?? error).split('\n')[0]! };
    }
  }
}

/** The `step.finished` of a review round that ends without a verdict. */
export function failedRound(s: LeafState, started: RunEvent): void {
  const step = fieldsOf(started, 'step');
  s.emit(
    'step.finished',
    { task: s.task, step: { ...step, text: `review round ${Number(step.n)}: failed` } },
    'warning',
  );
}

/** What the `step.finished` of a review round keeps: the verdict, the commit and its file. */
export function roundRecord(verdict: string, head: string, file: string): Body {
  return { deliver: { verdict, head, verdictFile: file } };
}

/**
 * The model and effort of the review of `head`, picked as the loop picks them (`reviewSettings`, `sessionModels`):
 * with the risk level of `## Risk` of the pull request, at least the expected level of the issue (without one the
 * highest is assumed), and the floor of the
 * diff. The fields of its `step.started`.
 */
function reviewModel(s: LeafState, at: Tracker, pull: Pull, head: string, body: string): Body {
  const { config, input } = s;
  const harness = config.deliver?.harness ?? 'claude';
  const settings = reviewSettings({
    flags: {},
    config: config.deliver?.review,
    implementer: { harnessName: harness },
  });
  let stated: string | undefined;
  try {
    stated = judgeRisk(at.pullBody(pull), body).review;
  } catch {
    // unreadable is unknown
  }
  const risk = stated ?? 'high';
  const reviewHarness = input.reviewHarness ?? (harness as HarnessName);
  // a model or effort set for another harness is none of the reviewer
  const own = settings.harnessName === reviewHarness ? settings : undefined;
  const { model, tier, tierFrom } = sessionModels({
    layers: input.layers ?? [],
    harness: harness as HarnessName,
    reviewHarness,
    reviewModel: own?.model,
  }).review(body, {
    risk,
    floor: () =>
      reviewFloor({
        tracker: at,
        refs: () => at.compareRefs(pull, head),
        protectedPaths: (base) => protectedListAt(at, base),
      }),
  });
  return {
    model,
    tier,
    ...(own?.effort && { effort: own.effort }),
    ...(tierFrom && { tierFrom }),
  };
}

/**
 * The next review round of the open pull request `pull` at `head`: its verdict file is new, its model picked and its
 * Feature read. `start` writes its `step.started`; `feature` says whether the Feature could be read.
 */
export function prepareReview(
  s: LeafState,
  w: StepAt,
  pull: Pull,
  head: string,
): { feature: ReturnType<typeof readFeature>; start: () => void } {
  const { all, issue, repo, runDir, task } = s;
  // numbered over the whole run as the limits gate numbers it, a restart too: the retry limit of a round applies,
  // and the verdict file of an earlier round is never removed or read as this one
  const round = reviewRound(all, issue, repo);
  const verdictFile = path.join(runDir, `${issue}.review-${round}.json`);
  rmSync(verdictFile, { force: true });
  const body = s.tracker.issue({ repo, number: issue })?.body ?? '';
  const picked = reviewModel(s, w.at, pull, head, body);
  const feature = readFeature(s, `review-${round}`, false);
  const failed = 'problem' in feature;
  const start = () =>
    s.emit('step.started', {
      task,
      step: { name: `review-${round}`, n: round, text: `review round ${round} of ${head}` },
      deliver: {
        role: 'reviewer',
        base: w.base,
        branch: pull.branch,
        pr: pull.url,
        number: pull.id,
        head,
        ...picked,
        verdictFile,
        ...(!failed && feature.file && { featureFile: feature.file }),
        // a failed read before this attempt used the second try of the step
        ...((failed || feature.retried) && { counted: 'retry' }),
      },
    });
  return { feature, start };
}

/** The verdict the gate verified, never the file read again. */
export function verifiedVerdict(verdict: 'approve' | 'changes', checked: GateResult): Verdict {
  const { findings, unmet } = checked.evidence;
  return {
    verdict,
    findings: Array.isArray(findings) ? (findings as Verdict['findings']) : [],
    unmet: Array.isArray(unmet) ? (unmet as string[]) : [],
  };
}

const issueNote = (review: unknown): boolean =>
  typeof review === 'object' &&
  review !== null &&
  (review as { issueNote?: unknown }).issueNote === true;

/**
 * What a verdict leaves behind, before the `step.finished` of its round: the review text on the pull request (the
 * reviewer only writes it into the verdict file, #1246), the mark of the loop and, with `deliver.review.issueNote`, the
 * note of the round on the issue (#1456). A failing call never stops the flow.
 */
export function publishVerdict(
  s: LeafState,
  w: StepAt,
  round: number,
  review: Verdict,
  head: string,
  content: string,
): void {
  const { at, cd } = w;
  // before the mark: the retro takes the comment before a `changes` mark as the review of the round
  const comment = reviewComment(round, review, head, content);
  try {
    at.commentOnce({ ...itemOf(s), id: Number(cd.number) }, comment.marker, comment.body);
  } catch {
    // a failing comment never stops the flow
  }
  recordMark(s, w, head, review);
  // before the event, as the mark: a caller that dies in between writes the same marker again
  if (!issueNote(s.config.deliver?.review)) return;
  const note = reviewNote(round, review, head, String(cd.pr));
  try {
    s.tracker.commentOnce(itemOf(s), note.marker, note.body);
  } catch {
    // a failing comment never stops the flow
  }
}

/**
 * The mark of the review on the pull request, as the loop records it (`recordVerdict`): a later run of the loop
 * takes the findings from it. A failed write is no verdict: the step goes on.
 */
function recordMark(s: LeafState, { at, cd }: StepAt, head: string, review: Verdict): void {
  const pull: Pull = {
    id: Number(cd.number),
    title: '',
    url: String(cd.pr),
    branch: String(cd.branch),
  };
  try {
    const risk = judgeRisk(
      at.pullBody(pull),
      s.tracker.issue({ repo: s.repo, number: s.issue })?.body ?? '',
    ).level;
    at.recordVerdict(pull, review, head, risk, leafExecutor(s.issue));
  } catch {
    // unreadable or not written: the next run reviews again
  }
}
