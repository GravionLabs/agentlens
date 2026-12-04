// The end of the run of one repository (run-repository.mts): a fully delivered milestone ends with the retro and the
// release pull request, which a person merges; a red base and a milestone that is not done are attention cases.
import { releaseGate } from './gates/release-gate.mts';
import { type Retro, firstLine, seeStop } from './repository-common.mts';
import type { RepositoryRun } from './repository-run.mts';
import { retro, triage } from './repository-triage.mts';
import type { Pull } from './tracker.mts';

/** What the release step left: the retro, the release pull request or why it failed. */
export type Release = { retro: Retro; error: string; url?: string };

/** Whether the milestone is delivered in full: nothing set aside, handed over, waiting or blocked, no stop. */
export function complete(r: RepositoryRun): boolean {
  return (
    Boolean(r.options.milestone) &&
    !r.signal.stopped &&
    r.aside.size === 0 &&
    r.handedOver.size === 0 &&
    !r.baseBlocked &&
    r.waiting.length === 0
  );
}

/**
 * The release of a delivered milestone: the retro (once per release) and the release pull request, never merged by
 * the loop. What needs a person goes to `needsYou`: open pull requests into the base of another milestone, open
 * release tests.
 */
export async function release(r: RepositoryRun): Promise<Release> {
  const done: Release = { retro: {}, error: '' };
  if (!complete(r)) return done;
  const { tracker } = r;
  const { base: BASE } = r.options;
  const milestone = r.options.milestone as string;
  try {
    if (tracker.items().length === 0 && r.merged.length === 0 && tracker.releaseCommits() === 0) {
      r.log(
        `milestone ${milestone} has no open issue and ${BASE} has no commit beyond ${tracker.defaultBranch()}, nothing to deliver`,
        'info',
      );
    } else if (r.dropped.size > 0) {
      r.log(
        `milestone ${milestone} is not released: the triage took ${[...r.dropped].map((nr) => `#${nr}`).join(', ')} out of the run`,
        'warn',
      );
    } else {
      await releasePull(r, milestone, done);
    }
  } catch (error) {
    r.needsYou = [];
    if (!r.signal.stopped) {
      r.log(`release pull request: ${firstLine(error)}`, 'bad');
      done.error = firstLine(error);
    }
  }
  return done;
}

/** The release gate passed the milestone: the retro, then the release pull request and its release tests. */
async function releasePull(r: RepositoryRun, milestone: string, done: Release): Promise<void> {
  const { tracker } = r;
  const { base: BASE } = r.options;
  const { evidence } = releaseGate({ tracker, milestone });
  const { unread } = evidence;
  if (unread.open) throw new Error(unread.open);
  // an item that is open by now: no release; the publish state and a ready pull request hold nothing back here
  if (evidence.open?.length !== 0) return;
  // a pull request into the base that is not of this milestone would be lost with the release branch: a person decides
  if (unread.pulls) r.log(`open pull requests into ${BASE} not read: ${unread.pulls}`, 'warn');
  for (const pull of evidence.pulls ?? []) {
    r.needsYou.push(
      `${pull.url} is open into ${BASE} and not in ${milestone}: merge, close or retarget it first`,
    );
  }
  let pull = await retroOf(r, milestone, evidence, done);
  // a stop request during the retro ends the run: the next run opens the release pull request
  if (r.signal.stopped && !pull) throw new Error('stopped');
  pull ??= tracker.ensureReleasePull();
  if (done.retro.url) {
    try {
      tracker.linkRetro(pull, done.retro.url);
    } catch (error) {
      retroFailed(r, done, `release pull request body not updated: ${firstLine(error)}`);
    }
  }
  done.url = pull.url;
  r.log(`release pull request: ${pull.url} (never merged by the loop)`, 'info');
  r.emit('step.finished', {
    task: 'release',
    step: { name: 'release-pr', text: 'release pull request' },
    links: [{ rel: 'pull-request', url: pull.url, title: pull.title }],
  });
  if (unread.releaseTests) throw new Error(unread.releaseTests);
  for (const test of evidence.releaseTests ?? []) {
    r.needsYou.push(`#${test.id} ${test.title}`);
    r.emit(
      'attention',
      {
        id: `release-test-${test.id}`,
        reason: 'deliver.release-test',
        text: `#${test.id} release test is open: a person tests the release candidate`,
        needsYou: true,
        links: [{ rel: 'issue', url: test.url }],
      },
      'warning',
    );
  }
}

const retroFailed = (r: RepositoryRun, done: Release, why: string) => {
  done.retro = { failed: why };
  r.log(`retro failed: ${why}`, 'warn');
};

/**
 * The retro of the milestone, once per release: the tracker says whether its comment exists. Without a Feature the
 * retro comments on the release pull request: that one is opened first and returned.
 */
async function retroOf(
  r: RepositoryRun,
  milestone: string,
  evidence: ReturnType<typeof releaseGate>['evidence'],
  done: Release,
): Promise<Pull | undefined> {
  if (!r.options.retro.enabled) return undefined;
  const { tracker } = r;
  let release: Pull | undefined;
  try {
    if (evidence.unread.retroDone)
      retroFailed(r, done, `retro comment not read: ${evidence.unread.retroDone}`);
    else if (evidence.retroDone) {
      done.retro = { url: evidence.retro };
      r.log(`retro: already posted, ${evidence.retro}`, 'info');
    } else {
      if (!tracker.hasRetroFeature()) release = tracker.ensureReleasePull();
      done.retro = await retro(r, milestone, release);
      if (done.retro.failed) retroFailed(r, done, done.retro.failed);
      else if (done.retro.url) r.log(`retro: ${done.retro.url}`, 'info');
    }
  } catch (error) {
    retroFailed(r, done, firstLine(error));
  }
  await seeStop();
  return release;
}

/** Whether the run delivered everything it could: no red base, no failed release, nothing aside, handed over or waiting. */
export function clean(r: RepositoryRun, done: Release): boolean {
  return (
    !r.baseBlocked &&
    !done.error &&
    r.aside.size === 0 &&
    r.handedOver.size === 0 &&
    r.waiting.length === 0
  );
}

/**
 * The attention cases of the end of the run: a red base, a milestone that is not done. The milestone event comes
 * before its triage, which a reader follows.
 */
export async function endCases(r: RepositoryRun, done: Release): Promise<void> {
  const { tracker, repairBug, baseBlocked } = r;
  const { milestone } = r.options;
  if (baseBlocked) {
    r.emit(
      'attention',
      {
        id: 'base-red',
        reason: 'deliver.base-red',
        text: `blocked: ${baseBlocked}`,
        needsYou: true,
        links: repairBug ? [{ rel: 'issue', url: repairBug.url }] : [],
      },
      'warning',
    );
    await triage(
      r,
      {
        kind: 'blocked',
        repo: tracker.repo,
        ...(repairBug && { issue: repairBug.id }),
        reason: 'deliver.base-red',
        text: `blocked: ${baseBlocked}`.slice(0, 1000),
      },
      repairBug,
    );
  }
  if (!milestone || r.signal.stopped) return;
  const ok = clean(r, done);
  r.emit(
    'deliver.milestone.done',
    {
      deliver: {
        repo: tracker.repo,
        milestone,
        merged: r.merged.length,
        aside: r.aside.size,
        pr: done.url,
      },
    },
    ok && !done.error ? 'success' : 'warning',
  );
  if (!ok)
    await triage(r, {
      kind: 'milestone-done',
      repo: tracker.repo,
      milestone,
      reason: 'deliver.incomplete',
      text: `milestone ${milestone}: merged ${r.merged.length}, set aside ${r.aside.size}, handed over ${r.handedOver.size}, waiting ${r.waiting.length}${done.error ? `, release pull request failed: ${done.error}` : ''}${done.url ? `, release ${done.url}` : ''}`.slice(
        0,
        1000,
      ),
    });
}
