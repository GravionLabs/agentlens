// Whether a workflow of the repository closes the issues merged into a branch: the release-branch automation of
// GravionLabs/ci (the reusable workflow release-branch.yml, or its action close-merged-issues), triggered by pushes to
// that branch. It also sets the milestone and closes parents, and it skips an issue that is closed already, so an
// executor closes nothing where it runs (#1245). There is no YAML parser here: `false` only when the file clearly does
// not close on such a push; whatever of its trigger is not understood counts as closing.

/** A `uses:` of the automation, as a repository calls it or from within GravionLabs/ci itself. */
const USES =
  /^\s*(?:-\s+)?uses\s*:\s*["']?(?:GravionLabs\/ci\/|\.\/)(?:\.github\/workflows\/release-branch\.ya?ml|versioning\/close-merged-issues)(?=[@"'\s]|$)/im;

type Line = { indent: number; text: string };

const unquoted = (text: string): string => text.trim().replace(/^(["'])(.*)\1$/, '$2');

/** `key: value` of a mapping line. */
const entry = (text: string): { key: string; value: string } | undefined => {
  const found = /^(["']?)([A-Za-z_-]+)\1\s*:(?:\s+(.*))?$/.exec(text);
  return found ? { key: found[2]!, value: (found[3] ?? '').trim() } : undefined;
};

/** The items of a list value, inline or as the lines below its key; `undefined` when not understood. */
function items(value: string, below: Line[]): string[] | undefined {
  const inline = /^\[(.*)\]$/.exec(value)?.[1];
  const raw =
    inline !== undefined
      ? inline.split(',').filter((item) => item.trim())
      : value
        ? [value]
        : below.map((line) => /^-\s+(.*)$/.exec(line.text)?.[1] ?? '');
  // anchors, aliases, flow and block scalars: quoted, a pattern may start with `*`
  if (!raw.length || raw.some((item) => !item.trim() || /^[[{&*|>]/.test(item.trim())))
    return undefined;
  return raw.map(unquoted);
}

/** A branch filter of GitHub against `branch`; `undefined` for a pattern with `?`, `+` or `[`. */
function matches(pattern: string, branch: string): boolean | undefined {
  if (/[?+[\]\\]/.test(pattern)) return undefined;
  const source = pattern
    .split(/(\*\*|\*)/)
    .map((part) =>
      part === '**' ? '.*' : part === '*' ? '[^/]*' : part.replace(/[.^${}()|]/g, '\\$&'),
    )
    .join('');
  return new RegExp(`^${source}$`).test(branch);
}

/** Whether the `push:` block runs for a push to `branch`. */
function pushRuns(block: Line[], branch: string): boolean {
  if (!block.length) return true;
  const keys = new Map<string, string[] | undefined>();
  const indent = block[0]!.indent;
  for (let i = 0; i < block.length; i++) {
    const found = block[i]!.indent === indent ? entry(block[i]!.text) : undefined;
    if (!found) continue;
    let end = i + 1;
    while (end < block.length && (block[end]!.indent > indent || block[end]!.text.startsWith('-')))
      end++;
    keys.set(found.key, items(found.value, block.slice(i + 1, end)));
  }
  if (keys.has('branches')) {
    let runs = false;
    for (const pattern of keys.get('branches') ?? ['**']) {
      const negated = pattern.startsWith('!');
      const hit = matches(negated ? pattern.slice(1) : pattern, branch);
      if (hit === undefined) return true;
      if (hit) runs = !negated;
    }
    return runs;
  }
  if (keys.has('branches-ignore'))
    return !(keys.get('branches-ignore') ?? []).some(
      (pattern) => matches(pattern, branch) === true,
    );
  // a filter of tags alone: no push to a branch runs it
  return !(keys.has('tags') || keys.has('tags-ignore'));
}

/** Whether the workflow file `content` closes the merged issues on a push to `branch`. */
export function closesOnPush(content: string, branch: string): boolean {
  const lines: Line[] = content
    .split(/\r?\n/)
    .map((line) => line.replace(/(^|\s)#.*$/, '').trimEnd())
    .filter((line) => line.trim())
    .map((line) => ({ indent: line.length - line.trimStart().length, text: line.trimStart() }));
  if (!lines.some((line) => USES.test(line.text))) return false;
  const at = lines.findIndex((line) => line.indent === 0 && entry(line.text)?.key === 'on');
  if (at < 0) return true;
  const inline = entry(lines[at]!.text)!.value;
  if (inline) {
    const events = /^\[.*\]$|^["']?[a-z_]+["']?$/.test(inline) ? items(inline, []) : undefined;
    return events ? events.includes('push') : true;
  }
  let end = at + 1;
  while (end < lines.length && (lines[end]!.indent > 0 || lines[end]!.text.startsWith('-'))) end++;
  const on = lines.slice(at + 1, end);
  if (!on.length) return true;
  if (on[0]!.text.startsWith('-')) return items('', on)?.includes('push') ?? true;
  const indent = on[0]!.indent;
  const top = on.filter((line) => line.indent === indent);
  if (top.some((line) => !entry(line.text))) return true;
  const push = on.findIndex((line) => line.indent === indent && entry(line.text)!.key === 'push');
  if (push < 0) return false;
  const value = entry(on[push]!.text)!.value;
  if (value && !['null', '~', '{}'].includes(value)) return true;
  let last = push + 1;
  while (last < on.length && on[last]!.indent > indent) last++;
  return pushRuns(on.slice(push + 1, last), branch);
}
