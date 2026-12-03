// The risk floor of a review picked by risk (`models.roles.review` `risk`): the implementer's risk level never selects a
// weaker review alone. Its inputs come from the tracker (the diff of the reviewed commit against its merge base) and
// the executor's protected list, never from a file or comment the worker writes.
import { HANDS_OFF, guardCheck } from './gates/guard.mts';
import { protectedList } from './protected-paths.mts';
import type { Tracker } from './tracker.mts';

/**
 * A larger diff is reviewed by `strong`: more changed files, more added plus deleted lines, or more characters in
 * added lines (long lines count few lines).
 */
export const REVIEW_FLOOR = { files: 15, lines: 400, characters: 40_000 };

/** `deliver.protectedPaths` of the project config at the commit, as the guard CLI reads it. Throws when unreadable. */
export function protectedListAt(tracker: Tracker, sha: string): string[] {
  const text = tracker.fileAt(sha, '.agents/config.json');
  const config: unknown = text === undefined ? {} : JSON.parse(text);
  if (!config || typeof config !== 'object' || Array.isArray(config))
    throw new Error('.agents/config.json is not an object');
  return protectedList(
    (config as { deliver?: { protectedPaths?: string[] } }).deliver?.protectedPaths,
  );
}

/**
 * Why the review of the commit `head` runs `strong` whatever the risk level says, else nothing: the diff against the
 * merge base changes a protected path (as the guard judges it), is larger than `REVIEW_FLOOR`, or cannot be read, as
 * a file without diff text (binary, too large).
 */
export function reviewFloor(input: {
  tracker: Tracker;
  /** The merge base and the reviewed commit. */
  refs(): { base: string; head: string };
  /** The protected list of the guard of this executor. */
  protectedPaths(base: string): string[];
}): string | undefined {
  const { tracker } = input;
  try {
    const { base, head } = input.refs();
    const diff = tracker.diffOf(base, head);
    if (diff.length > REVIEW_FLOOR.files) return `changes more than ${REVIEW_FLOOR.files} files`;
    if (diff.reduce((sum, file) => sum + file.lines, 0) > REVIEW_FLOOR.lines)
      return `changes more than ${REVIEW_FLOOR.lines} lines`;
    const unread = diff.find((file) => file.characters === undefined);
    if (unread) return `the diff cannot be read (no diff of ${unread.path})`;
    if (diff.reduce((sum, file) => sum + file.characters!, 0) > REVIEW_FLOOR.characters)
      return `changes more than ${REVIEW_FLOOR.characters} characters in added lines`;
    const check = guardCheck({
      files: diff.flatMap(({ path, previousPath }) =>
        previousPath === undefined ? [path] : [path, previousPath],
      ),
      compare: { refs: () => ({ base, head }), fileAt: (sha, file) => tracker.fileAt(sha, file) },
      protectedList: input.protectedPaths(base),
    });
    return check.result === 'pass' ? undefined : check.reason.replace(HANDS_OFF, '');
  } catch (error) {
    return `the diff cannot be read (${String((error as Error)?.message ?? error).split('\n')[0]})`;
  }
}
