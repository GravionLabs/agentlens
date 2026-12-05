// What the loop writes on the issue: the issue is the surface a person reads, the feature pull request is transport.
// Under the step script it also posts the review text on the pull request.
// Every comment starts with a marker, and the tracker posts a marker once (no repeat on resume).
import { createHash } from 'node:crypto';
import { type Verdict, reviewerText } from './review.mts';

/** The reason of the loop as one word of the marker; the first match wins. */
const KINDS: [RegExp, string][] = [
  [/^needs-decision: review still asks/, 'changes-remain'],
  [/^needs-decision/, 'needs-decision'],
  [/more than one open pull request/, 'more-pulls'],
  [/changes protected paths/, 'protected-paths'],
  [/could not read the changed files/, 'files-unreadable'],
  [/pushed after the review/, 'pushed-after-review'],
  [/(^|, )risk (medium|high)$/, 'merge-risk'],
  [/(^|, )no risk level /, 'merge-risk'],
  [/^high risk/, 'high-risk'],
  [/^review failed/, 'review-failed'],
  [/^resume limit/, 'resume-limit'],
  [/^red: /, 'red-checks'],
  [/conflict/, 'conflict'],
  [/^merge refused/, 'merge-refused'],
  [/^checks did not finish/, 'checks-unfinished'],
  [/^session timeout/, 'session-timeout'],
  [/^session/, 'session-failed'],
  [/^harness failed/, 'harness-failed'],
  [/^pull request closed/, 'pull-closed'],
];
export const reasonKind = (reason: string): string => {
  // the text a blocked session adds to the reason names no kind
  const own = reason.replace(/ \(session: blocked .*/s, '');
  return KINDS.find(([pattern]) => pattern.test(own))?.[1] ?? 'other';
};

/** Who wrote a note when it is not the legacy loop: the name in the text and the command that starts it again. */
export type Executor = { name: string; next: string };

/** The leaf flow for one issue (`leafStep`), the executor of its notes: a start reads the tracker. */
export const leafExecutor = (issue: number): Executor => ({
  name: 'deliver-loop',
  next: `deliver-loop --issues ${issue}`,
});

const NEXT: Record<string, (again: string) => string> = {
  'changes-remain': (again) =>
    `Read the findings on the pull request, fix them or adjust this issue, then ${again}.`,
  'needs-decision': (again) =>
    `Answer the open question on this issue, remove the label \`needs-decision\` if it is set, then ${again}.`,
  'more-pulls': (again) => `Close the stale pull request, then ${again}.`,
  'high-risk': () => 'The pull request is merged: check the change.',
};
const MERGE = (again: string) => `Check the pull request and merge it yourself, then ${again}.`;
const FIX = (again: string) => `Remove the cause, then ${again}.`;

export type Note = { marker: string; body: string };

/** Why a delivery ended without a merge, as the report of `leafStep` names it (`class`). */
export type EndClass = 'owner-merges' | 'owner-decides' | 'failed' | 'refused';

/** The class in plain words: the start of the hand-over comment. */
export const CLASS_WORDS: Record<EndClass, string> = {
  'owner-merges': 'Yours to merge.',
  'owner-decides': 'Yours to decide.',
  failed: 'The run failed.',
  refused: 'The host started no worker.',
};

export function handoverNote(input: {
  reason: string;
  /** Handed over by rule: a person merges the pull request. */
  planned: boolean;
  /** The head of the pull request, `none` without one. */
  head: string;
  urls: string[];
  risk?: string;
  /** The writer of the note when it is not the legacy loop. */
  executor?: Executor;
  /** The class of the end, when the writer names one. */
  endClass?: EndClass;
}): Note {
  const kind = reasonKind(input.reason);
  const who = input.executor ? `${input.executor.name} run` : 'deliver loop';
  const again = input.executor
    ? `start it again with \`${input.executor.next}\``
    : 'start the loop again';
  const marker = `<!-- deliver-handover: ${kind} ${input.head} -->`;
  // the reason may quote an agent or a file name: in a code span it mentions nobody and opens no marker
  const reason = input.reason.replace(/[\u0000-\u001f\u007f-\u009f`]+/g, ' ').slice(0, 1000);
  const body = [
    marker,
    `${input.endClass ? `${CLASS_WORDS[input.endClass]} ` : ''}The ${who} hands this issue to you.`,
    '',
    `- Reason: \`${reason}\``,
    `- Pull request: ${input.urls.length ? input.urls.join(', ') : 'none'}`,
    ...(input.risk ? [`- Risk: ${input.risk}`] : []),
    `- Next step: ${NEXT[kind]?.(again) ?? (input.planned ? MERGE(again) : FIX(again))}`,
  ].join('\n');
  return { marker, body };
}

/** One review round: the verdict and the counts; the findings themselves are in the comment on the pull request. */
export function reviewNote(round: number, verdict: Verdict, head: string, url: string): Note {
  const marker = `<!-- deliver-review-summary: ${round} ${verdict.verdict} ${head} -->`;
  const body = [
    marker,
    `Review round ${round}: \`${verdict.verdict}\``,
    '',
    `- Blocking findings: ${verdict.findings.length}`,
    `- Unmet criteria: ${verdict.unmet.length}`,
    `- Pull request: ${url} (the findings are in its review comment)`,
  ].join('\n');
  return { marker, body };
}

/** The most of the review text a comment takes: it is one argument of `gh`, on every platform. */
export const REVIEW_TEXT_MAX = 20_000;

/**
 * The review comment of a round on the pull request, from the verdict file `content`: its `comment`, without one the
 * findings and unmet criteria. The text is worker output and posted as data: bounded, in a code block it cannot close
 * (it mentions nobody) and without an HTML comment opener (executors read their marks back, ADR 0013).
 */
export function reviewComment(
  round: number,
  verdict: Verdict,
  head: string,
  content: string,
): Note {
  const digest = createHash('sha256').update(content).digest('hex').slice(0, 12);
  const marker = `<!-- deliver-review-text: ${round} ${head} ${digest} -->`;
  const listed = [
    ...verdict.findings.map((f) => `blocking: ${f.file}: ${f.summary}`),
    ...verdict.unmet.map((criterion) => `unmet: ${criterion}`),
  ].join('\n');
  const data = (reviewerText(content) ?? (listed || 'No blocking findings, no unmet criteria.'))
    .replace(/\r\n?/g, '\n')
    .replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]+/g, ' ')
    .replace(/<!--/g, '<! --');
  const cut = data.length > REVIEW_TEXT_MAX ? `${data.slice(0, REVIEW_TEXT_MAX)}\n… (cut)` : data;
  const longest = Math.max(2, ...(cut.match(/`+/g) ?? []).map((run) => run.length));
  const fence = '`'.repeat(longest + 1);
  const body = [
    marker,
    `Review round ${round} of ${head}: \`${verdict.verdict}\``,
    '',
    `${fence}text`,
    cut,
    fence,
  ].join('\n');
  return { marker, body };
}
