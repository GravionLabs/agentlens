import { milestoneKey } from './objective.mts';

/** `--milestone next`: the milestone the run takes the following ones from. */
export const NEXT = 'next';

/** The open milestones in milestone order (`M002` before `M010`, `M1.2` before `M1.10`); a title without a key is no release. */
export function openInOrder(milestones: { title: string; closed: boolean }[]): string[] {
  const keyed = milestones.flatMap((m) => {
    const key = m.closed ? undefined : milestoneKey(m.title);
    return key === undefined ? [] : [{ title: m.title, parts: key.split('.').map(Number) }];
  });
  const compare = (a: number[], b: number[]): number => {
    for (let i = 0; i < Math.max(a.length, b.length); i++) {
      const diff = (a[i] ?? 0) - (b[i] ?? 0);
      if (diff !== 0) return diff;
    }
    return 0;
  };
  return keyed.sort((a, b) => compare(a.parts, b.parts)).map((m) => m.title);
}

export type MilestoneRun = {
  /** The milestones of the repository, read again before each pick: one added during the run is worked in its turn. */
  milestones(): { title: string; closed: boolean }[];
  /** The milestone has an open leaf (a waiting one counts). */
  hasWork(title: string): Promise<boolean>;
  /** One run of the milestone (`runRepository`). */
  run(title: string): Promise<{ exitCode: number }>;
  log(text: string): void;
};

/** A run that ended done (0), blocked (2) or waiting for a handed-over pull request (3) lets the next milestone start. */
const GOES_ON = [0, 2, 3];

/**
 * The run of `--milestone next`: the first open milestone with an open leaf, then the following ones, each once, until
 * none is left or a run ends with an exit code that is not `GOES_ON` (stopped, harness failed, error). A milestone
 * whose leaves all wait ends blocked and does not stop the run. The release pull request of a milestone is opened by its
 * own run and never waited for here: a `Requires:` line holds the leaves that need it. The exit code is the first
 * that is not 0, else 0.
 */
export async function runMilestones(
  next: MilestoneRun,
): Promise<{ exitCode: number; ran: string[] }> {
  const ran: string[] = [];
  let exitCode = 0;
  for (;;) {
    let title: string | undefined;
    for (const candidate of openInOrder(next.milestones())) {
      if (ran.includes(candidate)) continue;
      if (await next.hasWork(candidate)) {
        title = candidate;
        break;
      }
    }
    if (title === undefined) break;
    ran.push(title);
    next.log(`milestone in work: ${title}`);
    const result = await next.run(title);
    if (exitCode === 0) exitCode = result.exitCode;
    if (!GOES_ON.includes(result.exitCode)) break;
  }
  if (ran.length === 0) next.log('no open milestone has an open issue');
  return { exitCode, ran };
}
