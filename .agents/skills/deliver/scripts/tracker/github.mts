// GitHub tracker: issues, sub-issue dependencies, pull requests and checks through the gh CLI.
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { LABEL_PREFIX, labelOf } from '../stage.mts';
import type { Executor } from '../handover.mts';
import { type ReviewMark, type Verdict, markBody, parseMark } from '../review.mts';
import { DEFERRED, HOLD_LABELS, blockReason, isKind, objectiveLeaves } from '../objective.mts';
import { verifyMark } from '../../../planner/scripts/ready-mark.mts';
import { syncLabels } from '../sync-labels.mts';
import type {
  BaseState,
  DiffFile,
  Gate,
  Item,
  Leaf,
  ObjectiveReader,
  PublishState,
  Pull,
  Selection,
  Subject,
  TrackedIssue,
  Tracker,
  TrackerContext,
} from '../tracker.mts';

// only these can change the text of an issue they wrote; anyone can write a comment
const TRUSTED = ['OWNER', 'MEMBER', 'COLLABORATOR'];

type Issue = {
  number: number;
  title: string;
  state: string;
  html_url: string;
  body: string | null;
  author_association: string;
  labels: { name: string }[];
  pull_request?: unknown;
  user?: { type?: string };
  milestone?: { number: number } | null;
};
type Milestone = { number: number; title: string; html_url: string; created_at?: string };
type RestIssue = {
  number: number;
  title: string;
  state: string;
  state_reason?: string | null;
  closed_at?: string | null;
  created_at?: string;
  html_url: string;
  repository_url: string;
  body: string | null;
  author_association?: string;
  labels: { name: string }[];
  milestone?: { title: string } | null;
};
type PullRecord = {
  number: number;
  title: string;
  html_url: string;
  head: { ref: string; repo: { full_name: string } | null };
  merged_at?: string | null;
  body?: string | null;
};
type Check = { name: string; bucket: string };
type WorkflowRun = {
  id: number;
  workflow_id: number;
  event: string;
  status: string;
  html_url: string;
};
type Job = { name: string; status: string; conclusion: string | null; html_url: string };

/**
 * The verdict of the checks of a pull request. The loop decides this itself and does not rely on the
 * ruleset: a login that may bypass the ruleset (an admin) merges through the API although a required
 * check is missing. Every required check must have reported and passed; a required check that has not
 * reported yet is pending, never green. Without required checks every reported check counts.
 */
export function checkVerdict(
  required: string[],
  checks: Check[],
): { state: 'red'; detail: string } | { state: 'pending' | 'green' } {
  const gating = required.length > 0 ? checks.filter((c) => required.includes(c.name)) : checks;
  const red = gating.filter((c) => c.bucket === 'fail');
  if (red.length > 0)
    return { state: 'red', detail: [...new Set(red.map((c) => c.name))].join(', ') };
  const passed = (c: Check) => c.bucket === 'pass' || c.bucket === 'skipping';
  const missing = required.some((name) => !gating.some((c) => c.name === name));
  return { state: missing || !gating.every(passed) ? 'pending' : 'green' };
}

/** The marker of the Bug about a red base branch: an open Bug that has it is reused. */
export const BASE_RED_MARKER = '<!-- deliver-base-red -->';

type CheckRun = {
  name: string;
  status: string;
  conclusion: string | null;
  html_url: string | null;
  details_url: string | null;
};

/** The state of the check runs of a commit, by the same rule as the checks of a pull request. */
export function baseVerdict(required: string[], runs: CheckRun[]): BaseState {
  const bucket = (run: CheckRun): string =>
    run.status !== 'completed'
      ? 'pending'
      : ['success', 'neutral'].includes(String(run.conclusion))
        ? 'pass'
        : run.conclusion === 'skipped'
          ? 'skipping'
          : 'fail';
  const verdict = checkVerdict(
    required,
    runs.map((run) => ({ name: run.name, bucket: bucket(run) })),
  );
  if (verdict.state !== 'red') return { state: verdict.state, failed: [] };
  const names = verdict.detail.split(', ');
  const failed = runs
    .filter(
      (run) => bucket(run) === 'fail' && (required.length === 0 || required.includes(run.name)),
    )
    .filter((run) => names.includes(run.name))
    .map((run) => ({ name: run.name, url: run.details_url ?? run.html_url ?? '' }));
  return { state: 'red', failed };
}

type Comment = {
  body: string | null;
  created_at: string;
  updated_at: string;
  user: { login: string } | null;
};

/**
 * The marks (`<!-- deliver-review: approve <sha> risk=high -->`) of the comments, oldest first. Only a comment of
 * `login` that starts with the mark and was never edited counts: anyone can write a comment.
 */
export function reviewMarks(comments: Comment[], login: string): ReviewMark[] {
  return comments.flatMap((comment) => {
    if (comment.user?.login !== login || comment.created_at !== comment.updated_at) return [];
    return parseMark(comment.body ?? '') ?? [];
  });
}

/** The body of a pull request closes issue `id` with a closing keyword (`Closes #12`, `fixes #12`, `Resolved #12`). */
export function closesIssue(body: string | null | undefined, id: number): boolean {
  return new RegExp(
    `\\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\\s*:?\\s+#${id}(?!\\d)`,
    'i',
  ).test(body ?? '');
}

/**
 * The merged pull request of issue `id` (head `<type>/<id>-…` of this repository) that was merged at or after
 * `since`, the moment the issue was last opened, and that closes the issue (`closes` decides; by default a closing
 * keyword in its body). A merged pull request that does not close it (an ADR step of the issue) is no delivery.
 * The newest one wins.
 */
export function mergedPullSince(
  records: PullRecord[],
  repo: string,
  id: number,
  since: string,
  closes: (p: PullRecord) => boolean = (p) => closesIssue(p.body, id),
): PullRecord | undefined {
  return records
    .filter(
      (p) =>
        p.merged_at &&
        Date.parse(p.merged_at) >= Date.parse(since) &&
        p.head.repo?.full_name === repo &&
        new RegExp(`^[a-z]+/${id}-`).test(p.head.ref) &&
        closes(p),
    )
    .sort((a, b) => Date.parse(b.merged_at ?? '') - Date.parse(a.merged_at ?? ''))[0];
}

/** The open pull requests of issue `id` (head `<type>/<id>-…` of this repository), the oldest first. */
export function openPullsOf(records: PullRecord[], repo: string, id: number): PullRecord[] {
  return records
    .filter((p) => p.head.repo?.full_name === repo && new RegExp(`^[a-z]+/${id}-`).test(p.head.ref))
    .sort((a, b) => a.number - b.number);
}

/** jq over a file of a compare: the characters of the added lines of its patch (no `+`), null without a patch. */
export const ADDED_CHARACTERS =
  '(if .patch then ([.patch | split("\\n")[] | select(startswith("+")) | length - 1] | add // 0) else null end)';

/** The default branch takes merge commits (its ruleset allows only those, and the Conventional Commits stay visible); every other base takes squash. */
export function mergeMethodFor(base: string, defaultBranch: string): 'merge' | 'squash' {
  return base === defaultBranch ? 'merge' : 'squash';
}

const isFeature = (issue: Issue): boolean =>
  issue.labels.some((l) => l.name === 'feature') || issue.title.startsWith('[Feature]');

/** An issue the loop delivers: a PBI or a Bug, not a pull request. */
const isWork = (issue: Issue): boolean =>
  !issue.pull_request && issue.labels.some((l) => l.name === 'pbi' || l.name === 'bug');

const tracked = (issue: RestIssue): TrackedIssue => ({
  repo: issue.repository_url.split('/repos/')[1] as string,
  number: issue.number,
  title: issue.title,
  url: issue.html_url,
  body: issue.body ?? '',
  labels: issue.labels.map((l) => l.name),
  state: issue.state === 'closed' ? 'closed' : 'open',
  ...(issue.state_reason && { stateReason: issue.state_reason }),
  ...(issue.closed_at && { closedAt: issue.closed_at }),
  ...(issue.created_at && { createdAt: issue.created_at }),
  ...(issue.milestone && { milestone: issue.milestone.title }),
});

/** A job that releases or publishes, by its name (as `github-release` finds the failed release run). */
const PUBLISH_JOB = /release|publish/i;
/** How many runs of the default branch are searched for one with a publish job. */
const PUBLISH_RUNS = 10;

/** The body with exactly one line `Retro: <url>`: an earlier one is replaced, else it is appended. */
export function withRetroLine(body: string | null | undefined, url: string): string {
  const line = `Retro: ${url}`;
  const text = (body ?? '').trimEnd();
  if (/^Retro: .*$/m.test(text)) return text.replace(/^Retro: [^\r\n]*/m, () => line);
  return text ? `${text}\n\n${line}` : line;
}

/** At most this many rate-limit waits in a row (primary and secondary together); the next error is thrown. */
export const RATE_LIMIT_WAITS = 3;
/** Seconds of the consecutive waits of a secondary limit: `gh` does not print `Retry-After` on an error. */
export const SECONDARY_BACKOFF = [60, 120, 300];
/** The longest wait for a primary limit, in seconds. */
const MAX_PRIMARY_WAIT = 3600;

/** A failed `gh` call that says it hit a rate limit (primary or secondary). */
export const isRateLimit = (text: string): boolean =>
  /rate limit|abuse detection|HTTP 429/i.test(text);

/** Seconds until the reset of an exhausted limit in the answer of `gh api rate_limit`; undefined when none is exhausted. */
export function primaryWait(answer: string, nowSeconds: number): number | undefined {
  try {
    const resources = Object.values(JSON.parse(answer).resources ?? {}) as {
      remaining: number;
      reset: number;
    }[];
    const resets = resources.filter((r) => r.remaining === 0).map((r) => r.reset);
    if (resets.length === 0) return undefined;
    return Math.min(MAX_PRIMARY_WAIT, Math.max(1, Math.ceil(Math.max(...resets) - nowSeconds)));
  } catch {
    return undefined;
  }
}

const tickMs = (): number => Number(process.env.DELIVER_TICK_MS ?? 1000);
// a blocking sleep: the tracker is synchronous, so a signal handler does not run during a wait (the `stop` file does)
const pause = (ms: number): void => {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
};

export function create({
  cwd,
  repo: named,
  base,
  selection,
  trustAuthors,
  requireReady,
  stopFile,
  onStop,
  onExhausted,
  log,
}: TrackerContext): Tracker {
  const run = (args: string[], env?: Record<string, string>): string =>
    execFileSync('gh', args, {
      cwd,
      ...(env ? { env: { ...process.env, ...env } } : {}),
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      // the default of 1 MB is too small for the lists of a large repository
      maxBuffer: 256 * 1024 * 1024,
    }).trim();
  let waitsInARow = 0;
  let secondaryInARow = 0;
  /** Waits `seconds` (times DELIVER_TICK_MS) in slices of one second; false when the stop request ended it. */
  const wait = (seconds: number): boolean => {
    for (let second = 0; second < seconds; second++) {
      if (stopFile && existsSync(stopFile)) return false;
      pause(tickMs());
    }
    return !(stopFile && existsSync(stopFile));
  };
  // an argument that is an object is an environment added to the process: the token of the session
  const gh = (...input: (string | Record<string, string>)[]): string => {
    const env = input.find((a): a is Record<string, string> => typeof a === 'object');
    const args = input.filter((a): a is string => typeof a === 'string');
    for (;;) {
      try {
        const out = run(args, env);
        waitsInARow = 0;
        secondaryInARow = 0;
        return out;
      } catch (error) {
        const e = error as { stderr?: string; message?: string };
        // stderr only: the message of the error repeats the arguments (an issue title may say "rate limit")
        if (!isRateLimit(e.stderr ?? '')) throw error;
        if (waitsInARow >= RATE_LIMIT_WAITS) {
          onExhausted?.(error as Error);
          throw error;
        }
        waitsInARow++;
        let seconds: number | undefined;
        try {
          seconds = primaryWait(run(['api', 'rate_limit'], env), Date.now() / 1000);
        } catch {
          // unreadable: treated like a secondary limit
        }
        const kind = seconds === undefined ? 'secondary' : 'primary';
        seconds ??= SECONDARY_BACKOFF[Math.min(secondaryInARow++, SECONDARY_BACKOFF.length - 1)];
        log?.(
          `gh hit a ${kind} rate limit: waits ${seconds} s (${waitsInARow} of ${RATE_LIMIT_WAITS})`,
        );
        if (!wait(seconds)) {
          onStop?.();
          throw new Error('stopped during a rate-limit wait');
        }
      }
    }
  };
  const api = <T,>(route: string): T => JSON.parse(gh('api', route));
  const list = <T,>(route: string): T[] =>
    (JSON.parse(gh('api', route, '--paginate', '--slurp')) as T[][]).flat();
  const repo = named ?? gh('repo', 'view', '--json', 'nameWithOwner', '-q', '.nameWithOwner');

  const findMilestone = (title: string): Milestone | undefined =>
    list<Milestone>(`repos/${repo}/milestones?state=all&per_page=100`).find(
      (m) => m.title === title || m.title.startsWith(`${title} `),
    );
  let milestoneCache: Milestone | undefined;
  const milestone = (): Milestone => {
    if (milestoneCache) return milestoneCache;
    const found = findMilestone(String(selection.milestone));
    if (!found) throw new Error(`milestone ${selection.milestone} not found in ${repo}`);
    milestoneCache = found;
    return found;
  };

  // the author association of every issue read as work, by `owner/repo#n`
  const authors = new Map<string, string>();
  const toItem = (issue: Issue): Item => {
    authors.set(`${repo}#${issue.number}`, issue.author_association);
    return {
      id: issue.number,
      title: issue.title,
      url: issue.html_url,
      labels: issue.labels.map((l) => l.name),
      body: issue.body ?? '',
    };
  };

  /** The open PBI and Bug sub-issues of the Feature that belong to this repository. */
  const workBelow = (feature: number): Issue[] =>
    list<Issue & { repository_url: string }>(
      `repos/${repo}/issues/${feature}/sub_issues?per_page=100`,
    ).filter((i) => i.state === 'open' && i.repository_url.endsWith(`/repos/${repo}`) && isWork(i));

  /** The items of a milestone or a Feature selection, by number; an issue below a Feature names it. */
  const selected = ({ feature: only, skipDeferred }: Selection, of = milestone): Item[] => {
    const found = new Map<number, Item>();
    const add = (issue: Issue, feature?: number) => {
      if (!found.get(issue.number)?.feature)
        found.set(issue.number, { ...toItem(issue), ...(feature && { feature }) });
    };
    if (only) {
      const feature = Number(only);
      for (const issue of workBelow(feature)) add(issue, feature);
    } else {
      const open = list<Issue>(
        `repos/${repo}/issues?milestone=${of().number}&state=open&per_page=100`,
      );
      for (const issue of open.filter(isWork)) add(issue);
      const deferred = (i: Issue) =>
        !!skipDeferred && i.labels.some((l) => l.name.toLowerCase() === DEFERRED);
      for (const feature of open.filter((i) => !i.pull_request && isFeature(i) && !deferred(i)))
        for (const issue of workBelow(feature.number)) add(issue, feature.number);
    }
    return [...found.values()].sort((a, b) => a.id - b.id);
  };

  // the Bugs about a red base of this run: part of its items, although no milestone or Feature holds them
  const baseBugs = new Set<number>();
  const withBaseBugs = (items: Item[]): Item[] => {
    const missing = [...baseBugs].filter((nr) => !items.some((item) => item.id === nr));
    const bugs = missing
      .map((nr) => api<Issue>(`repos/${repo}/issues/${nr}`))
      .filter((issue) => issue.state === 'open')
      .map(toItem);
    return [...items, ...bugs];
  };

  /** The parent issue of `id` when it is a Feature of this repository. */
  const featureAbove = (id: number): Issue | undefined => {
    try {
      const parent = api<Issue & { repository_url: string }>(`repos/${repo}/issues/${id}/parent`);
      return parent.repository_url.endsWith(`/repos/${repo}`) && isFeature(parent)
        ? parent
        : undefined;
    } catch (error) {
      // no parent
      if (/HTTP 404/.test((error as { stderr?: string }).stderr ?? '')) return undefined;
      throw error;
    }
  };

  /** `undefined` for HTTP 404 (and 410, a deleted issue). */
  const found = <T,>(route: string): T | undefined => {
    try {
      return api<T>(route);
    } catch (error) {
      if (/HTTP (404|410)/.test((error as { stderr?: string }).stderr ?? '')) return undefined;
      throw error;
    }
  };
  const reader: ObjectiveReader = {
    issue(ref) {
      const issue = found<RestIssue>(`repos/${ref.repo}/issues/${ref.number}`);
      return issue && tracked(issue);
    },
    parent(ref) {
      const issue = found<RestIssue>(`repos/${ref.repo}/issues/${ref.number}/parent`);
      return issue && tracked(issue);
    },
    subIssues: (ref) =>
      list<RestIssue>(`repos/${ref.repo}/issues/${ref.number}/sub_issues?per_page=100`).map(
        (issue) => {
          const read = tracked(issue);
          if (issue.author_association)
            authors.set(`${read.repo}#${read.number}`, issue.author_association);
          return read;
        },
      ),
    milestones: (name) =>
      list<{ title: string; state: string }>(`repos/${name}/milestones?state=all&per_page=100`).map(
        (m) => ({ title: m.title, closed: m.state === 'closed' }),
      ),
    hasTag: (name, tag) => !!found(`repos/${name}/git/ref/tags/${encodeURIComponent(tag)}`),
    openObjectives: (owner) => {
      const q = encodeURIComponent(`user:${owner} label:objective state:open is:issue`);
      const pages = JSON.parse(
        gh('api', `search/issues?q=${q}&per_page=100`, '--paginate', '--slurp'),
      ) as { items: RestIssue[] }[];
      return pages.flatMap((page) => page.items).map(tracked);
    },
    blockers: (ref) =>
      list<{ number: number; state: string; state_reason?: string | null; repository_url: string }>(
        `repos/${ref.repo}/issues/${ref.number}/dependencies/blocked_by`,
      ).map((b) => ({
        repo: b.repository_url.split('/repos/')[1] as string,
        number: b.number,
        state: b.state,
        ...(b.state_reason && { stateReason: b.state_reason }),
      })),
    ...(requireReady && {
      readyReason: (ref: { repo: string; number: number }) => {
        // the check of `ready-mark.mts verify`, read-only: the label, the marker of a trusted author, the body hash
        const issue = api<RestIssue>(`repos/${ref.repo}/issues/${ref.number}`);
        const comments = list<{ id: number; body: string | null; author_association: string }>(
          `repos/${ref.repo}/issues/${ref.number}/comments?per_page=100`,
        ).map((c) => ({
          id: c.id,
          body: c.body ?? '',
          authorAssociation: c.author_association,
        }));
        const refused = () => {
          throw new Error('the ready mark is only read here');
        };
        const verdict = verifyMark(
          {
            issue: () => ({
              body: issue.body ?? '',
              labels: issue.labels.map((l) => l.name),
              comments,
            }),
            addLabel: refused,
            removeLabel: refused,
            postComment: refused,
            editComment: refused,
          },
          ref.number,
        );
        if (verdict.result === 'pass') return undefined;
        return verdict.evidence?.recorded ? 'not ready: changed since its acceptance' : 'not ready';
      },
    }),
  };

  const checksOf = (id: number): Check[] => {
    try {
      return JSON.parse(gh('pr', 'checks', String(id), '--repo', repo, '--json', 'name,bucket'));
    } catch (error) {
      const { stdout, stderr } = error as { stdout?: string; stderr?: string };
      // gh exits non-zero for pending or failed checks and still prints the list
      try {
        return JSON.parse(String(stdout));
      } catch {
        if (/no checks reported/i.test(String(stderr))) return [];
        // a failed call is not "no checks": without required checks an empty list would count as green
        throw error;
      }
    }
  };

  let lastFailed: BaseState['failed'] = [];
  let requiredCache: string[] | undefined;
  const required = (): string[] => {
    if (requiredCache) return requiredCache;
    const names: string[] = [];
    try {
      const rules = api<
        { type: string; parameters?: { required_status_checks?: { context: string }[] } }[]
      >(`repos/${repo}/rules/branches/${base}`);
      for (const rule of rules) {
        if (rule.type !== 'required_status_checks') continue;
        names.push(...(rule.parameters?.required_status_checks ?? []).map((c) => c.context));
      }
    } catch {
      // no rulesets readable
    }
    try {
      // classic branch protection
      const route = `repos/${repo}/branches/${encodeURIComponent(base)}/protection/required_status_checks`;
      names.push(...(api<{ contexts?: string[] }>(route).contexts ?? []));
    } catch {
      // none, or not readable with this login
    }
    requiredCache = [...new Set(names)];
    return requiredCache;
  };

  return {
    name: 'github',
    repo,
    ...reader,

    subject(): Subject {
      if (selection.milestone) {
        const m = milestone();
        return { kind: 'github.milestone', id: m.title, title: m.title, url: m.html_url };
      }
      if (selection.feature) {
        const feature = api<Issue>(`repos/${repo}/issues/${selection.feature}`);
        return {
          kind: 'github.issue',
          id: `${repo}#${feature.number}`,
          title: `#${feature.number} ${feature.title}`,
          url: feature.html_url,
        };
      }
      return {
        kind: 'github.repository',
        id: repo,
        title: `${repo} ${(selection.issues ?? []).map((nr) => `#${nr}`).join(', ')}`,
        url: `https://github.com/${repo}`,
      };
    },

    items(): Item[] {
      if (selection.issues) {
        return withBaseBugs(
          selection.issues
            .map((nr) => api<Issue>(`repos/${repo}/issues/${nr.trim()}`))
            .filter((issue) => issue.state === 'open' && !issue.pull_request)
            .map(toItem),
        );
      }
      return withBaseBugs(selected(selection));
    },

    leaves(ref: string): Leaf[] | undefined {
      const number = /^#?([1-9]\d*)$/.exec(ref)?.[1];
      if (!number) {
        const named = findMilestone(ref);
        return named && selected({ milestone: ref }, () => named);
      }
      const issue = found<Issue>(`repos/${repo}/issues/${number}`);
      if (!issue || issue.pull_request) return undefined;
      if (isFeature(issue)) return selected({ feature: number });
      if (!isKind(issue, 'epic') && !isKind(issue, 'objective')) return undefined;
      return objectiveLeaves(`${repo}#${number}`, reader).map(({ issue: leaf, held }) => ({
        id: leaf.number,
        title: leaf.title,
        url: leaf.url,
        labels: leaf.labels,
        body: leaf.body,
        repo: leaf.repo,
        ...(held && { held }),
      }));
    },

    itemSubject(item: Item): Subject {
      return {
        kind: 'github.issue',
        id: `${repo}#${item.id}`,
        title: `#${item.id} ${item.title}`,
        url: item.url,
      };
    },

    parentFeature(item: Item): Item | undefined {
      const parent = featureAbove(item.id);
      if (!parent) return undefined;
      if (!trustAuthors && !TRUSTED.includes(parent.author_association)) {
        log?.(`#${item.id} parent #${parent.number} ignored: its author has no write access`);
        return undefined;
      }
      return toItem(parent);
    },

    setStage(item: Item, stage: Parameters<Tracker['setStage']>[1]): void {
      const route = `repos/${repo}/issues/${item.id}/labels`;
      const names = list<{ name: string }>(`${route}?per_page=100`).map((l) =>
        l.name.toLowerCase(),
      );
      const target = stage && labelOf(stage);
      for (const name of names) {
        if (!name.startsWith(LABEL_PREFIX) || name === target) continue;
        try {
          gh('api', '-X', 'DELETE', `${route}/${encodeURIComponent(name)}`);
        } catch (error) {
          // removed meanwhile
          if (!/HTTP 404/.test((error as { stderr?: string }).stderr ?? '')) throw error;
        }
      }
      if (target && !names.includes(target))
        gh('api', '-X', 'POST', route, '-f', `labels[]=${target}`);
    },

    syncStageLabels(): string[] {
      return syncLabels((...args) => gh(...args), repo);
    },

    removeLabel(item: Item, label: string): void {
      // only the loop writes the stage labels, and never through this call
      if (label.toLowerCase().startsWith(LABEL_PREFIX)) throw new Error(`refused: ${label}`);
      try {
        gh(
          'api',
          '-X',
          'DELETE',
          `repos/${repo}/issues/${item.id}/labels/${encodeURIComponent(label)}`,
        );
      } catch (error) {
        // not on the issue (any more)
        if (!/HTTP 404/.test((error as { stderr?: string }).stderr ?? '')) throw error;
      }
    },

    issueMark(nr: number) {
      const issue = api<Issue>(`repos/${repo}/issues/${nr}`);
      const comments = list<{ id: number; body: string | null; author_association: string }>(
        `repos/${repo}/issues/${nr}/comments?per_page=100`,
      ).map((c) => ({ id: c.id, body: c.body ?? '', authorAssociation: c.author_association }));
      return { body: issue.body ?? '', labels: issue.labels.map((l) => l.name), comments };
    },

    labelPull(pull: Pull, label: string): void {
      gh('api', '-X', 'POST', `repos/${repo}/issues/${pull.id}/labels`, '-f', `labels[]=${label}`);
    },

    rerunJob(job: number, env: Record<string, string>): void {
      if (!Number.isSafeInteger(job) || job < 1) throw new Error(`invalid job id: ${job}`);
      gh('api', '-X', 'POST', `repos/${repo}/actions/jobs/${job}/rerun`, env);
    },

    commentOnce(item: Item, marker: string, body: string): void {
      const route = `repos/${repo}/issues/${item.id}/comments`;
      const login = gh('api', 'user', '--jq', '.login');
      // anyone can write the marker: only the comment of the loop itself counts as posted
      const posted = list<Comment>(`${route}?per_page=100`).some(
        (c) => c.user?.login === login && (c.body ?? '').startsWith(marker),
      );
      if (!posted) gh('api', '-X', 'POST', route, '-f', `body=${body}`);
    },

    recordVerdict(
      pull: Pull,
      review: Verdict,
      head: string,
      risk?: string,
      executor?: Executor,
    ): void {
      const body = markBody(review, head, risk, executor);
      gh('api', '-X', 'POST', `repos/${repo}/issues/${pull.id}/comments`, '-f', `body=${body}`);
    },

    recordedVerdicts(pull: Pull): ReviewMark[] {
      const login = gh('api', 'user', '--jq', '.login');
      return reviewMarks(
        list<Comment>(`repos/${repo}/issues/${pull.id}/comments?per_page=100`),
        login,
      );
    },

    waitReason(item: Item): string | undefined {
      const held = item.labels.find((name) => HOLD_LABELS.includes(name));
      if (held) return held;
      const own = item.repo ?? repo;
      const author = authors.get(`${own}#${item.id}`) ?? 'NONE';
      if (!trustAuthors && !TRUSTED.includes(author)) {
        return `author has no write access (${author.toLowerCase()}), --trust-authors delivers it`;
      }
      return (
        blockReason(
          { repo: own, number: item.id },
          reader.blockers({ repo: own, number: item.id }),
          reader,
        ) ?? reader.readyReason?.({ repo: own, number: item.id })
      );
    },

    needsDecision(item: Item): boolean {
      return api<Issue>(`repos/${repo}/issues/${item.id}`).labels.some(
        (l) => l.name === 'needs-decision',
      );
    },

    pullOf(item: Item): Pull | undefined {
      const [found, ...others] = openPullsOf(
        list<PullRecord>(`repos/${repo}/pulls?state=open&base=${base}&per_page=100`),
        repo,
        item.id,
      );
      return (
        found && {
          id: found.number,
          title: found.title,
          url: found.html_url,
          branch: found.head.ref,
          ...(others.length > 0 && { others: others.map((p) => p.html_url) }),
        }
      );
    },

    mergedPullOf(item: Item): Pull | undefined {
      // the issue counts as opened at its creation or at its last reopening
      const issue = api<Issue & { created_at: string }>(`repos/${repo}/issues/${item.id}`);
      const reopened = list<{ event: string; created_at: string }>(
        `repos/${repo}/issues/${item.id}/events?per_page=100`,
      )
        .filter((e) => e.event === 'reopened')
        .map((e) => e.created_at)
        .sort()
        .pop();
      // the newest closed pull requests first: one page holds the recent merges
      const closed = api<PullRecord[]>(
        `repos/${repo}/pulls?state=closed&base=${base}&sort=updated&direction=desc&per_page=100`,
      );
      // closing references that the body does not spell out (a linked pull request) are read per candidate
      const found = mergedPullSince(closed, repo, item.id, reopened ?? issue.created_at, (p) => {
        if (closesIssue(p.body, item.id)) return true;
        try {
          const refs = JSON.parse(
            gh('pr', 'view', String(p.number), '--repo', repo, '--json', 'closingIssuesReferences'),
          ) as { closingIssuesReferences?: { number: number }[] };
          return (refs.closingIssuesReferences ?? []).some((r) => r.number === item.id);
        } catch {
          return false;
        }
      });
      return (
        found && {
          id: found.number,
          title: found.title,
          url: found.html_url,
          branch: found.head.ref,
        }
      );
    },

    pullBody(pull: Pull): string {
      const record = JSON.parse(gh('api', `repos/${repo}/pulls/${pull.id}`)) as PullRecord;
      return record.body ?? '';
    },

    pullRequest(id: number): { pull: Pull; base: string } {
      const record = JSON.parse(gh('api', `repos/${repo}/pulls/${id}`)) as PullRecord & {
        base: { ref: string };
      };
      return {
        pull: {
          id: record.number,
          title: record.title,
          url: record.html_url,
          branch: record.head.ref,
        },
        base: record.base.ref,
      };
    },

    gate(pull: Pull): Gate {
      const view = JSON.parse(
        gh('pr', 'view', String(pull.id), '--repo', repo, '--json', 'state,mergeable,headRefOid'),
      );
      if (view.state === 'MERGED') return { state: 'merged' };
      if (view.state === 'CLOSED') return { state: 'closed' };
      if (view.mergeable === 'CONFLICTING')
        return { state: 'conflict', detail: `conflict with ${base}` };
      const checks = checksOf(pull.id);
      const verdict = checkVerdict(required(), checks);
      if (verdict.state === 'red') return verdict;
      // mergeable is UNKNOWN while GitHub computes it
      const ready = verdict.state === 'green' && view.mergeable === 'MERGEABLE';
      return {
        state: ready ? 'ready' : 'pending',
        reported: checks.length > 0,
        head: view.headRefOid,
      };
    },

    failedChecks(pull: Pull): { name: string; log: string }[] {
      const checks = JSON.parse(
        gh('pr', 'checks', String(pull.id), '--repo', repo, '--json', 'name,bucket,link'),
      ) as { name: string; bucket: string; link?: string }[];
      return checks
        .filter((c) => c.bucket === 'fail')
        .map((c) => {
          const job = /\/actions\/runs\/\d+\/job\/(\d+)/.exec(c.link ?? '')?.[1];
          let log = `no job log (${c.link ?? 'no link'})`;
          if (job) {
            try {
              // the tail holds the failure; a log has no limit of its own
              log = gh('run', 'view', '--repo', repo, '--job', job, '--log-failed')
                .split('\n')
                .slice(-150)
                .join('\n');
            } catch {
              log = `job log not readable (${c.link})`;
            }
          }
          return { name: c.name, log };
        });
    },

    merge(pull: Pull, head: string): void {
      try {
        const method = mergeMethodFor(base, this.defaultBranch());
        gh(
          'api',
          '-X',
          'PUT',
          `repos/${repo}/pulls/${pull.id}/merge`,
          '-f',
          `merge_method=${method}`,
          '-f',
          `commit_title=${pull.title} (#${pull.id})`,
          // only the commit whose checks were read: a later push is refused
          '-f',
          `sha=${head}`,
        );
      } catch (error) {
        const stderr = String((error as { stderr?: string }).stderr ?? error);
        throw new Error(stderr.trim().split('\n')[0]);
      }
    },

    closeIssue(item: Item): void {
      const route = `repos/${repo}/issues/${item.id}`;
      // closed already, by GitHub or automation of the repository: its reason stays
      if (api<Issue>(route).state === 'closed') return;
      gh('api', '-X', 'PATCH', route, '-f', 'state=closed', '-f', 'state_reason=completed');
    },

    dropBranch(pull: Pull): void {
      try {
        gh('api', '-X', 'DELETE', `repos/${repo}/git/refs/heads/${pull.branch}`);
      } catch {
        // the repository may delete merged branches itself
      }
    },

    requiredChecks(): string[] {
      return required();
    },

    baseState(): BaseState {
      const pages = JSON.parse(
        gh(
          'api',
          `repos/${repo}/commits/${encodeURIComponent(base)}/check-runs?per_page=100`,
          '--paginate',
          '--slurp',
        ),
      ) as { check_runs: CheckRun[] }[];
      const state = baseVerdict(
        required(),
        pages.flatMap((page) => page.check_runs),
      );
      lastFailed = state.failed;
      return state;
    },

    rerunFailed(env: Record<string, string>): void {
      // one run per URL: several failed jobs of a workflow run are rerun together
      const runs = new Set(
        lastFailed.map((f) => /\/actions\/runs\/(\d+)/.exec(f.url)?.[1]).filter(Boolean),
      );
      if (runs.size === 0) throw new Error('no workflow run to rerun');
      for (const id of runs)
        gh('api', '-X', 'POST', `repos/${repo}/actions/runs/${id}/rerun-failed-jobs`, env);
    },

    rerunChecks(pull: Pull): number {
      const checks = JSON.parse(
        gh('pr', 'checks', String(pull.id), '--repo', repo, '--json', 'bucket,link'),
      ) as { bucket: string; link?: string }[];
      // a failed or cancelled job; one call per workflow run reruns all of its jobs of that kind
      const runs = new Set(
        checks
          .filter((c) => c.bucket === 'fail' || c.bucket === 'cancel')
          .map((c) => /\/actions\/runs\/(\d+)/.exec(c.link ?? '')?.[1])
          .filter((id): id is string => Boolean(id)),
      );
      if (runs.size === 0) throw new Error('no workflow run to rerun');
      for (const id of runs)
        gh('api', '-X', 'POST', `repos/${repo}/actions/runs/${id}/rerun-failed-jobs`);
      return runs.size;
    },

    reportBaseRed(failed: BaseState['failed'], env: Record<string, string>): Item {
      const open = list<Issue>(`repos/${repo}/issues?labels=bug&state=open&per_page=100`).find(
        (i) =>
          !i.pull_request &&
          (i.body ?? '').includes(BASE_RED_MARKER) &&
          (trustAuthors || TRUSTED.includes(i.author_association) || i.user?.type === 'Bot'),
      );
      if (open) {
        baseBugs.add(open.number);
        return toItem(open);
      }
      const checks = [...new Set(failed.map((f) => f.name))].join(', ');
      const body = [
        BASE_RED_MARKER,
        '',
        `## Reproduction`,
        '',
        `The required checks of \`${base}\` are red:`,
        '',
        ...failed.map((f) => `- ${f.name}: ${f.url}`),
        '',
        '## Acceptance Criteria',
        '',
        `- [ ] the required checks of \`${base}\` are green`,
        '',
        'Filed by the deliver loop.',
      ].join('\n');
      const fields = [
        '-f',
        `title=[Bug] fix: ${base} is red (${checks})`,
        '-f',
        `body=${body}`,
        '-f',
        'labels[]=bug',
      ];
      const filed: Issue = JSON.parse(
        gh('api', '-X', 'POST', `repos/${repo}/issues`, ...fields, env),
      );
      baseBugs.add(filed.number);
      return toItem(filed);
    },

    changedFiles(pull: Pull): string[] {
      // names only: the full records of a large pull request are many megabytes
      return gh(
        'api',
        `repos/${repo}/pulls/${pull.id}/files?per_page=100`,
        '--paginate',
        '--jq',
        '.[] | .filename, (.previous_filename // empty)',
      )
        .split('\n')
        .filter(Boolean);
    },

    diffOf(base: string, head: string): DiffFile[] {
      // one answer holds at most 300 files: a diff that long is far above every limit a caller judges
      const files = JSON.parse(
        gh(
          'api',
          `repos/${repo}/compare/${base}...${head}`,
          '--jq',
          // the length of the added lines only: the texts of a large diff are many megabytes
          `[.files[] | {filename, previous_filename, status, sha, additions, deletions, characters: ${ADDED_CHARACTERS}}]`,
        ),
      ) as {
        filename: string;
        previous_filename: string | null;
        status: string;
        sha: string;
        additions: number;
        deletions: number;
        characters: number | null;
      }[];
      /** The blob of the file at the merge base. */
      const blobAt = (file: string) =>
        gh(
          'api',
          `repos/${repo}/contents/${file.split('/').map(encodeURIComponent).join('/')}?ref=${base}`,
          '--jq',
          '.sha',
        );
      return files.map((file) => {
        const { filename, previous_filename: previous, additions, deletions } = file;
        if (!filename || !Number.isInteger(additions) || !Number.isInteger(deletions))
          throw new Error(`incomplete diff of ${base}...${head}`);
        const lines = additions + deletions;
        let characters = file.characters ?? undefined;
        // no patch: a rename is pure only when the content is the same blob (a changed binary has no lines either).
        // A longer list is above the file limit anyway: no read per file then.
        if (
          characters === undefined &&
          file.status === 'renamed' &&
          previous &&
          lines === 0 &&
          files.length <= 100 &&
          blobAt(previous) === file.sha
        )
          characters = 0;
        return {
          path: filename,
          ...(previous && { previousPath: previous }),
          lines,
          ...(characters !== undefined && { characters }),
        };
      });
    },

    compareRefs(pull: Pull, head?: string): { base: string; head: string } {
      const record = JSON.parse(gh('api', `repos/${repo}/pulls/${pull.id}`)) as {
        base: { ref: string };
        head: { sha: string };
      };
      const sha = head ?? record.head.sha;
      const base = gh(
        'api',
        `repos/${repo}/compare/${encodeURIComponent(record.base.ref)}...${sha}`,
        '--jq',
        '.merge_base_commit.sha',
      );
      if (!base) throw new Error('no merge base');
      return { base, head: sha };
    },

    fileAt(sha: string, file: string): string | undefined {
      try {
        const out = gh(
          'api',
          `repos/${repo}/contents/${file.split('/').map(encodeURIComponent).join('/')}?ref=${sha}`,
          '--jq',
          'if type == "object" and .type == "file" then .content else "" end',
        );
        if (!out) throw new Error(`${file} is not a file`);
        return Buffer.from(out, 'base64').toString('utf8');
      } catch (error) {
        // only a missing file is an answer; the status is on stderr
        if (/HTTP 404/.test((error as { stderr?: string }).stderr ?? '')) return undefined;
        throw error;
      }
    },

    defaultBranch(): string {
      return gh('repo', 'view', repo, '--json', 'defaultBranchRef', '-q', '.defaultBranchRef.name');
    },

    releaseTests(): Item[] {
      if (!selection.milestone) return [];
      return list<Issue>(
        `repos/${repo}/issues?milestone=${milestone().number}&state=open&per_page=100`,
      )
        .filter((i) => !i.pull_request && i.labels.some((l) => l.name === 'release-test'))
        .sort((a, b) => a.number - b.number)
        .map(toItem);
    },

    releaseCommits(): number {
      const target = this.defaultBranch();
      return Number(gh('api', `repos/${repo}/compare/${target}...${base}`, '-q', '.ahead_by'));
    },

    foreignPulls(): Pull[] {
      if (!selection.milestone) return [];
      // every issue of the milestone, closed ones too: a pull request of a delivered issue is no foreign one
      const members = new Set(
        list<Issue>(`repos/${repo}/issues?milestone=${milestone().number}&state=all&per_page=100`)
          .filter((issue) => !issue.pull_request)
          .map((issue) => issue.number),
      );
      const named = (p: PullRecord) =>
        [...members].some(
          (id) => new RegExp(`^[a-z]+/${id}-`).test(p.head.ref) || closesIssue(p.body, id),
        );
      return list<PullRecord>(`repos/${repo}/pulls?state=open&base=${base}&per_page=100`)
        .filter((p) => !named(p))
        .sort((a, b) => a.number - b.number)
        .map((p) => ({ id: p.number, title: p.title, url: p.html_url, branch: p.head.ref }));
    },

    publishState(): PublishState {
      const branch = encodeURIComponent(this.defaultBranch());
      const runs = api<{ workflow_runs: WorkflowRun[] }>(
        `repos/${repo}/actions/runs?branch=${branch}&per_page=50`,
      )
        .workflow_runs.filter((r) => r.event === 'push' || r.event === 'workflow_dispatch')
        .slice(0, PUBLISH_RUNS);
      // newer runs that are not completed and have no publish job yet: it starts after the jobs it needs
      const early = new Map<number, string>();
      for (const run of runs) {
        const jobs = api<{ jobs: Job[] }>(
          `repos/${repo}/actions/runs/${run.id}/jobs?per_page=100`,
        ).jobs.filter((j) => PUBLISH_JOB.test(j.name) && j.conclusion !== 'skipped');
        if (jobs.length === 0) {
          if (run.status !== 'completed') early.set(run.workflow_id, run.html_url);
          continue;
        }
        const next = early.get(run.workflow_id);
        if (next) return { state: 'running', url: next };
        const failed = jobs.find(
          (j) => j.status === 'completed' && !['success', 'neutral'].includes(String(j.conclusion)),
        );
        if (failed) return { state: 'failed', url: failed.html_url };
        const running = jobs.find((j) => j.status !== 'completed');
        return running ? { state: 'running', url: running.html_url } : { state: 'ok' };
      }
      return { state: 'none' };
    },

    releasePull(): Pull | undefined {
      const owner = repo.split('/')[0];
      const route = `repos/${repo}/pulls?state=open&base=${this.defaultBranch()}&head=${owner}:${base}&per_page=100`;
      const found = list<PullRecord>(route)[0];
      return (
        found && {
          id: found.number,
          title: found.title,
          url: found.html_url,
          branch: found.head.ref,
        }
      );
    },

    ensureReleasePull(): Pull {
      const target = this.defaultBranch();
      let found = this.releasePull();
      if (!found) {
        const url = gh(
          'pr',
          'create',
          '--repo',
          repo,
          '--base',
          target,
          '--head',
          base,
          '--title',
          `release: ${base}`,
          '--body',
          `Release pull request of ${selection.milestone ?? base}. Merged by a person, never by the loop.`,
        );
        found = this.releasePull() ?? {
          id: Number(url.split('/').pop()),
          title: `release: ${base}`,
          url,
          branch: base,
        };
      }
      return found;
    },

    hasRetroFeature(): boolean {
      if (!selection.milestone) return false;
      const issues = list<Issue>(
        `repos/${repo}/issues?milestone=${milestone().number}&state=all&per_page=100`,
      );
      return issues.some((issue) => !issue.pull_request && !!featureAbove(issue.number));
    },

    isRetroComment(url: string, marker: string): boolean {
      const id = /^https:\/\/[^/]+\/([^/]+\/[^/]+)\/(?:issues|pull)\/\d+#issuecomment-(\d+)$/.exec(
        url,
      );
      if (!id || id[1] !== repo) return false;
      const comment = api<{ body: string | null; html_url: string }>(
        `repos/${repo}/issues/comments/${id[2]}`,
      );
      return comment.html_url === url && (comment.body ?? '').startsWith(marker);
    },

    retroComment(marker: string): string | undefined {
      // one list for the Feature and the release pull request; the retro is younger than the milestone
      const since = selection.milestone ? milestone().created_at : undefined;
      return list<{
        body: string | null;
        html_url: string;
        author_association: string;
        user: { type?: string } | null;
      }>(`repos/${repo}/issues/comments?per_page=100${since ? `&since=${since}` : ''}`)
        .filter(
          // anyone can write the marker
          (c) =>
            (c.body ?? '').startsWith(marker) &&
            (TRUSTED.includes(c.author_association) || c.user?.type === 'Bot'),
        )
        .at(-1)?.html_url;
    },

    linkRetro(pull: Pull, url: string): void {
      const route = `repos/${repo}/pulls/${pull.id}`;
      const body = withRetroLine(api<PullRecord>(route).body, url);
      gh('api', '-X', 'PATCH', route, '-f', `body=${body}`);
    },

    sessionEnv(token: string): Record<string, string> {
      // gh reads GH_TOKEN; git push must use it too, not a stored credential of the user
      const n = Number(process.env.GIT_CONFIG_COUNT ?? 0);
      return {
        GH_TOKEN: token,
        GITHUB_TOKEN: token,
        GIT_CONFIG_COUNT: String(n + 2),
        [`GIT_CONFIG_KEY_${n}`]: 'credential.helper',
        [`GIT_CONFIG_VALUE_${n}`]: '',
        [`GIT_CONFIG_KEY_${n + 1}`]: 'credential.helper',
        [`GIT_CONFIG_VALUE_${n + 1}`]: '!gh auth git-credential',
      };
    },
  };
}
