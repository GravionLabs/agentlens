// The review of a delivered issue is its own session (`/deliver-review`, ADR 0009): its settings and the
// verdict it writes to DELIVER_REVIEW_FILE. The file is written by an agent: it is validated, never trusted.
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import type { Executor } from './handover.mts';
import { HARNESSES, type Harness } from './harness.mts';
import { RISK_LEVELS } from './resolve-model.mts';
import type { Item, Tracker } from './tracker.mts';

export type Verdict = {
  verdict: 'approve' | 'changes';
  findings: { severity: 'blocking'; file: string; summary: string }[];
  unmet: string[];
};

const text = (value: unknown): value is string => typeof value === 'string' && value.trim() !== '';
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);

/**
 * The verdict of the file content, `undefined` when it breaks the contract. An `approve` with a finding or an
 * unmet criterion, and a `changes` with neither, contradict themselves and are invalid too.
 */
export function parseVerdict(content: string): Verdict | undefined {
  let value: unknown;
  try {
    value = JSON.parse(content);
  } catch {
    return undefined;
  }
  if (!object(value)) return undefined;
  const { verdict, findings, unmet } = value;
  if (verdict !== 'approve' && verdict !== 'changes') return undefined;
  if (!Array.isArray(findings) || !Array.isArray(unmet)) return undefined;
  const valid = findings.every(
    (f) => object(f) && f.severity === 'blocking' && text(f.file) && text(f.summary),
  );
  if (!valid || !unmet.every(text)) return undefined;
  if ((findings.length + unmet.length === 0) !== (verdict === 'approve')) return undefined;
  return { verdict, findings, unmet } as Verdict;
}

/** The `comment` of the file content: the review text of a reviewer that posts none itself (`--no-comment`). */
export function reviewerText(content: string): string | undefined {
  try {
    const value: unknown = JSON.parse(content);
    return object(value) && text(value.comment) ? value.comment : undefined;
  } catch {
    return undefined;
  }
}

/** The findings and unmet criteria as one line of the report, without control characters. */
export function findingsLine(verdict: Verdict): string {
  const parts = [
    ...verdict.findings.map((f) => `${f.file}: ${f.summary}`),
    ...verdict.unmet.map((criterion) => `unmet: ${criterion}`),
  ];
  const line = parts.join('; ').replace(/[\u0000-\u001f\u007f-\u009f]+/g, ' ');
  return line.length > 500 ? `${line.slice(0, 500)}…` : line;
}

// the sections of a Feature the review reads; `In scope` and `Out of scope` also come as headings of their own
const FEATURE_SECTION = /^##\s+(scope|in scope|out of scope|acceptance criteria)\b/i;

/**
 * The text of `<nr>.feature.md`: title, URL and the Scope (with Out of scope) and Acceptance Criteria sections of
 * the parent Feature. Everything else of its body is left out; a `## ` line in a code fence is no heading.
 */
export function featureText(feature: { title: string; url: string; body: string }): string {
  const kept: string[] = [];
  let keep = false;
  let fence: string | undefined;
  for (const line of feature.body.split(/\r?\n/)) {
    const marker = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker) {
      if (!fence) fence = marker;
      else if (marker.startsWith(fence)) fence = undefined;
    } else if (!fence && /^##?\s/.test(line)) keep = FEATURE_SECTION.test(line);
    if (keep) kept.push(line);
  }
  const sections =
    kept.join('\n').trim() || 'The Feature has no Scope or Acceptance Criteria section.';
  return `# ${feature.title}\n\n${feature.url}\n\n${sections}\n`;
}

/**
 * Writes the parent Feature of `item` to `<nr>.feature.md` in the run folder, for `--feature-file` of its review:
 * the file, or `undefined` without a parent Feature. A failed read or write throws.
 */
export function writeFeatureFile(
  tracker: Pick<Tracker, 'parentFeature'>,
  item: Item,
  runDir: string,
): string | undefined {
  const feature = tracker.parentFeature(item);
  if (!feature) return undefined;
  const file = path.join(runDir, `${item.id}.feature.md`);
  mkdirSync(runDir, { recursive: true });
  writeFileSync(file, featureText(feature));
  return file;
}

export { RISK_LEVELS };

const RISK_HEADING = /^##\s+risk\s*#*\s*$/i;
const RISK_LINE = /^\s*Level:\s*(low|medium|high)(?=[\s.,;]|$)/;
const MERGE_LEAD = /^\s*Merge:\s*lead(?=[\s.,;]|$)/i;
const LOWERED = /^\s*Lowered:\s*\S+(?:\s+\S+){2,}/i;

/**
 * The lines of the `## Risk` section of a body. The body is the claim of an agent: text in a code fence or an HTML
 * comment is no section.
 */
function riskLines(body: string): string[] {
  const lines: string[] = [];
  let inside = false;
  let fence: string | undefined;
  for (const line of body.replace(/<!--[\s\S]*?(-->|$)/g, '').split(/\r?\n/)) {
    const marker = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker) {
      if (!fence) fence = marker;
      else if (marker.startsWith(fence)) fence = undefined;
    } else if (fence) continue;
    else if (/^##?\s/.test(line)) inside = RISK_HEADING.test(line);
    else if (inside) lines.push(line);
  }
  return lines;
}

/**
 * The risk level of a pull request or issue: the `Level: <level>.` line of the `## Risk` section of its body
 * (`github-pull-request`, `github-issue`). `undefined` without the section, without such a line or with an unknown
 * word; several levels count as the highest.
 */
export function riskOfBody(body: string): string | undefined {
  let found = -1;
  for (const line of riskLines(body)) {
    const level = RISK_LINE.exec(line)?.[1];
    if (level) found = Math.max(found, RISK_LEVELS.indexOf(level));
  }
  return RISK_LEVELS[found];
}

/** What the `## Risk` of the pull request and the expected risk of its issue add up to (ADR 0020). */
export type RiskJudgment = {
  /** The level the gates (`guard`, `merge-approved`) judge; `undefined` without a level in the pull request. */
  level?: string;
  /** The level the review tier uses: the higher of the two, a lowered pull request included. */
  review?: string;
  /** The expected level of the issue, the floor. */
  expected?: string;
  /** The pull request states a level below the floor and gives a sentence for it (`Lowered: <why>`). */
  lowered: boolean;
  /** The issue accepts its high risk: `Level: high.` and `Merge: lead.` in its `## Risk`; the lead merges. */
  accepted: boolean;
  /** The pull request states a level above the expected level of its issue (#1427: recorded at the merge). */
  raised: boolean;
};

const higher = (a: string | undefined, b: string | undefined): string | undefined =>
  RISK_LEVELS.indexOf(a ?? '') >= RISK_LEVELS.indexOf(b ?? '') ? (a ?? b) : b;

/**
 * The risk of a pull request with the expected risk of its issue as the floor: the level of the pull request counts
 * when it is at least the floor, or lower with a sentence of its own (`Lowered: <why>` in its `## Risk`); else the
 * floor counts. Without a level in the pull request there is none (a person merges), and without one in the issue
 * the pull request counts alone. The review tier takes the higher level whatever the pull request says. The marker
 * `Merge: lead.` is read from the issue only: the pull request is written by the implementer.
 */
export function judgeRisk(prBody: string, issueBody = ''): RiskJudgment {
  const stated = riskOfBody(prBody);
  const expected = riskOfBody(issueBody);
  const rank = (level: string | undefined) => RISK_LEVELS.indexOf(level ?? '');
  const lowered =
    stated !== undefined &&
    expected !== undefined &&
    rank(stated) < rank(expected) &&
    riskLines(prBody).some((line) => LOWERED.test(line));
  const accepted =
    expected === 'high' && riskLines(issueBody).some((line) => MERGE_LEAD.test(line));
  if (stated === undefined) return { expected, lowered: false, accepted, raised: false };
  const raised = expected !== undefined && rank(stated) > rank(expected);
  return {
    level: lowered ? stated : higher(stated, expected),
    review: higher(stated, expected),
    ...(expected && { expected }),
    lowered,
    accepted,
    raised,
  };
}

/** The number of the issue a branch `<type>/<nr>-<slug>` is for. */
export function issueOfBranch(branch: string): number | undefined {
  const nr = /^[a-z]+\/([1-9]\d*)-/.exec(branch)?.[1];
  return nr ? Number(nr) : undefined;
}

/** A verdict the loop recorded on a pull request; `review` is the validated verdict of a `changes` mark. */
export type ReviewMark = {
  verdict: Verdict['verdict'];
  head: string;
  risk?: string;
  review?: Verdict;
};

const MARK = /^<!-- deliver-review: (approve|changes) (\S+?)(?: risk=([a-z]+))? -->/;
const VERDICT_LINE = /^<!-- deliver-review-verdict: ([A-Za-z0-9+/]+={0,2}) -->$/m;
// a comment holds at most 65536 characters: a longer verdict line is left out
const VERDICT_LINE_MAX = 60_000;

/**
 * The comment that records a verdict: the mark line, for `changes` the verdict as base64 JSON (agent text could
 * close an HTML comment), then one readable line. The risk token is left out without a level.
 */
export function markBody(
  review: Verdict,
  head: string,
  risk?: string,
  executor?: Executor,
): string {
  const level = risk && RISK_LEVELS.includes(risk) ? ` risk=${risk}` : '';
  const lines = [`<!-- deliver-review: ${review.verdict} ${head}${level} -->`];
  if (review.verdict === 'changes') {
    const { verdict, unmet } = review;
    const findings = review.findings.map(({ severity, file, summary }) => ({
      severity,
      file,
      summary,
    }));
    const encoded = Buffer.from(JSON.stringify({ verdict, findings, unmet })).toString('base64');
    if (encoded.length <= VERDICT_LINE_MAX)
      lines.push(`<!-- deliver-review-verdict: ${encoded} -->`);
  }
  const writer = executor ? `${executor.name} run` : 'deliver loop';
  lines.push(`The ${writer} recorded the review verdict \`${review.verdict}\` for ${head}.`);
  return lines.join('\n');
}

/**
 * The mark of a comment body, `undefined` when it does not start with one. An unknown risk and a verdict line that
 * is not a valid verdict of the same kind are left out: the body is read, never trusted.
 */
export function parseMark(body: string): ReviewMark | undefined {
  const mark = MARK.exec(body);
  if (!mark) return undefined;
  const result: ReviewMark = { verdict: mark[1] as Verdict['verdict'], head: mark[2] as string };
  if (mark[3] && RISK_LEVELS.includes(mark[3])) result.risk = mark[3];
  const line = VERDICT_LINE.exec(body);
  if (result.verdict === 'changes' && line) {
    const review = parseVerdict(Buffer.from(line[1] as string, 'base64').toString('utf8'));
    if (review?.verdict === 'changes') result.review = review;
  }
  return result;
}

export const REVIEW_KEYS = ['model', 'harness', 'effort', 'issueNote'];

export const RETRO_KEYS = ['enabled', 'model'];

// a model name goes into the command line: never one that reads as an option
const MODEL_NAME = /^[A-Za-z0-9][\w.:/[\]-]*$/;

/**
 * The settings of the retro session after a milestone: `--no-retro`, then `deliver.retro`; the model defaults to
 * the one of the role `retro` (`defaultModel`). Throws an Error whose message names the wrong setting.
 */
export function retroSettings(input: {
  disabled?: boolean;
  config: unknown;
  defaultModel: string;
}): {
  enabled: boolean;
  model: string;
} {
  // the string form (`off`, `milestone`, `always`) of older configs: `off` stops the retro, the others turn it on
  const config = object(input.config) ? input.config : {};
  // off by default (#1456): `deliver.retro` `milestone` or `always`, or `{ enabled: true }`, turns it on
  const enabled =
    typeof input.config === 'string' ? input.config !== 'off' : (config.enabled ?? false);
  if (typeof enabled !== 'boolean') throw new Error('deliver.retro.enabled is true or false');
  const model = config.model ?? input.defaultModel;
  if (typeof model !== 'string' || !MODEL_NAME.test(model))
    throw new Error('the retro model (deliver.retro.model) is no model name');
  return { enabled: enabled && !input.disabled, model };
}

export type ReviewSettings = {
  harnessName: string;
  harness: Harness;
  /** Set by `--review-model` or `deliver.review.model`; else the role `review` decides per issue. */
  model?: string;
  effort?: string;
};

/**
 * The settings of the review session: the flag, then `deliver.review`, else the harness of the implementer.
 * Throws an Error whose message names the wrong setting.
 */
export function reviewSettings(input: {
  flags: { model?: string; harness?: string };
  config: unknown;
  implementer: { harnessName: string };
}): ReviewSettings {
  const config = object(input.config) ? input.config : {};
  const harnessName = String(
    input.flags.harness ?? config.harness ?? input.implementer.harnessName,
  );
  if (!Object.hasOwn(HARNESSES, harnessName))
    throw new Error(
      `unknown review harness "${harnessName}": one of ${Object.keys(HARNESSES).join(', ')}`,
    );
  const harness = HARNESSES[harnessName];
  const model = input.flags.model ?? config.model;
  if (model !== undefined && (typeof model !== 'string' || !MODEL_NAME.test(model)))
    throw new Error('the review model (--review-model, deliver.review.model) is no model name');
  const { effort } = config;
  if (effort !== undefined && !harness.efforts.includes(effort as string))
    throw new Error(
      `deliver.review.effort of ${harnessName} is one of ${harness.efforts.join(', ')}`,
    );
  return { harnessName, harness, model, effort: effort as string | undefined };
}
