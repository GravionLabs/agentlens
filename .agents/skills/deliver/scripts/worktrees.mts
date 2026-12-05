// The worktrees of the loop (`<repo>-wt-<nr>` and `<repo>-wt-<nr>-review`, beside the checkout) are removed after the
// merge, at the end of a run and by `--clean`. One rule guards all three: a worktree with uncommitted changes or a
// commit that is on no remote is never removed; it is kept and named.

import { execFileSync } from 'node:child_process';
import path from 'node:path';

export type Removal = { dir: string; removed: boolean; reason?: string };

const git = (cwd: string, ...args: string[]): string =>
  execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();

/**
 * A squash merge leaves local commits that no remote ref contains (and a pruned branch leaves none to compare).
 * The work has landed when every file the worktree changed since the merge base has the same content on a remote ref.
 */
function landed(dir: string): boolean {
  const refs = git(dir, 'for-each-ref', '--format=%(refname)', 'refs/remotes')
    .split('\n')
    .filter(Boolean);
  for (const ref of refs) {
    if (ref.endsWith('/HEAD')) continue;
    try {
      const mergeBase = git(dir, 'merge-base', ref, 'HEAD');
      const files = git(dir, 'diff', '--name-only', '-z', mergeBase, 'HEAD')
        .split('\0')
        .filter(Boolean);
      if (files.length === 0) continue; // only empty commits: nothing proves they landed
      git(dir, 'diff', '--quiet', ref, 'HEAD', '--', ...files);
      return true;
    } catch {
      // differs on this ref, or no merge base: try the next one
    }
  }
  return false;
}

/** Why a worktree must stay (uncommitted changes, commits on no remote, unreadable), else `undefined`. */
export function unsafeReason(dir: string): string | undefined {
  try {
    if (git(dir, 'status', '--porcelain')) return 'uncommitted changes';
    const unpushed = Number(git(dir, 'rev-list', '--count', 'HEAD', '--not', '--remotes'));
    if (unpushed > 0 && !landed(dir))
      return `${unpushed} unpushed commit${unpushed === 1 ? '' : 's'}`;
    return undefined;
  } catch {
    // when the state cannot be read, nothing is deleted
    return 'state unreadable';
  }
}

/** Removes one worktree unless it holds work that is not pushed; `dryRun` only says what would happen. */
export function removeWorktree(root: string, dir: string, dryRun = false): Removal {
  const reason = unsafeReason(dir);
  if (reason) return { dir, removed: false, reason };
  if (dryRun) return { dir, removed: true };
  try {
    git(root, 'worktree', 'remove', '--force', dir);
    return { dir, removed: true };
  } catch (error) {
    const text = String((error as { stderr?: string }).stderr || (error as Error).message);
    return { dir, removed: false, reason: `not removed: ${text.trim().split('\n')[0]}` };
  }
}

/** `git worktree list` prints forward slashes on Windows: compare paths in the native form (and case-blind there). */
const native = (dir: string): string => {
  const resolved = path.resolve(dir.trim());
  return process.platform === 'win32' ? resolved.toLowerCase() : resolved;
};

/** The worktrees of the loop of a checkout: `<root>-wt-*`, without the main worktree. */
export function loopWorktrees(root: string): string[] {
  const prefix = `${native(root)}-wt-`;
  return git(root, 'worktree', 'list', '--porcelain')
    .split('\n')
    .filter((line) => line.startsWith('worktree '))
    .map((line) => path.resolve(line.slice('worktree '.length).trim()))
    .filter((dir) => native(dir).startsWith(prefix));
}

/** The number a worktree of the loop belongs to (`…-wt-12` and `…-wt-12-review`), else `undefined`. */
export function issueOfWorktree(root: string, dir: string): number | undefined {
  const found = /^(\d+)(-review)?$/.exec(native(dir).slice(`${native(root)}-wt-`.length));
  return found ? Number(found[1]) : undefined;
}

/**
 * Removes the worktrees of the loop that `want` accepts (given the issue number, `undefined` for a name that is no
 * issue); `want` left out takes every one (`--clean`). Never rejects: what stays comes back with its reason.
 */
export function sweepWorktrees(
  root: string,
  options: { want?: (issue: number | undefined) => boolean; dryRun?: boolean } = {},
): Removal[] {
  const results: Removal[] = [];
  try {
    for (const dir of loopWorktrees(root)) {
      if (options.want && !options.want(issueOfWorktree(root, dir))) continue;
      results.push(removeWorktree(root, dir, options.dryRun));
    }
    if (!options.dryRun) git(root, 'worktree', 'prune');
  } catch {
    // a checkout that git cannot list has nothing to sweep
  }
  return results;
}

/** The lines that say what a sweep did; `verb` is `removed` or `would remove`. */
export function describeSweep(results: Removal[], dryRun = false): string[] {
  const lines: string[] = [];
  for (const r of results)
    lines.push(
      r.removed
        ? `${dryRun ? 'would remove' : 'removed'} worktree ${r.dir}`
        : `worktree kept: ${r.dir} (${r.reason})`,
    );
  return lines;
}
