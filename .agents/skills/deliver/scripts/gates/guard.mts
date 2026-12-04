// Gate `guard`: the merge guard of delivery (ADR 0012, references/gates.md). A pull request that changes a protected
// path, or whose risk is above `mergeRisk`, is handed to the owner; the loop never merges it. `guardCheck` is the
// check every executor calls in-process; the CLI below wraps it:
//   node scripts/gates/guard.mts <pr> [--head <sha>] [--merge-risk <level>] [--paths-only] [--tracker <name>]
// The risk level is read from the `## Risk` section of the pull request with the expected risk of its issue as the
// floor (`judgeRisk`, ADR 0020); no flag sets it. An issue with a valid ready mark (`planner` `ready-mark.mts`, #1370)
// is merged within its plan (#1427): the level hands nothing over, a protected path its Technical Notes name passes,
// a workflow change never does.
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { cargoTomlKeys } from '../cargo-toml.mts';
import { directoryPackagesPropsKeys } from '../directory-packages-props.mts';
import { goModKeys } from '../go-mod.mts';
import {
  MANIFESTS,
  WORKFLOWS,
  exceptedManifest,
  protectedHits,
  protectedList,
  technicalNotes,
} from '../protected-paths.mts';
import { pyprojectTomlKeys } from '../pyproject-toml.mts';
import { pnpmWorkspaceKeys } from '../pnpm-workspace.mts';
import { RISK_LEVELS, issueOfBranch, judgeRisk } from '../review.mts';
import { type Tracker, loadTracker } from '../tracker.mts';
import { type GateResult, UsageError, gateMain } from './result.mts';

/** The end of every reason the owner decides on: the loop hands the pull request over. */
export const HANDS_OFF = ', merge it yourself';
/** The reason without a level: the highest one is assumed, so a person merges. */
export const NO_RISK = 'no risk level in ## Risk of the pull request';
/** The ready mark of `planner` (#1370), a sibling skill: loaded when needed, missing means no ready issue. */
const READY_MARK = new URL('../../../planner/scripts/ready-mark.mts', import.meta.url).href;
/** How often the changed files are read before the guard gives up and hands over. */
export const GUARD_READS = 3;

// A `package.json` whose difference is only in these keys is no hit. A fixed list: a repository cannot widen it.
const DEPENDENCY_KEYS = [
  'dependencies',
  'devDependencies',
  'peerDependencies',
  'optionalDependencies',
];
const sameJson = (a: unknown, b: unknown) =>
  JSON.stringify(sortKeys(a)) === JSON.stringify(sortKeys(b));
function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortKeys);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>)
        .sort(([x], [y]) => (x < y ? -1 : x > y ? 1 : 0))
        .map(([k, v]) => [k, sortKeys(v)]),
    );
  }
  return value;
}

/** The message of a failed command: its stderr, else the error itself, first line only. */
const firstLine = (error: unknown): string =>
  String((error as { stderr?: string }).stderr || (error as Error).message || error)
    .trim()
    .split('\n')[0];

/** How the guard reads the two sides of a manifest: the tracker of the pull request. */
export type Compare = {
  /** The merge base and the judged commit; read only when a manifest is hit. Throws when unknown. */
  refs(): { base: string; head: string };
  /** The content of the file at the commit, `undefined` when it does not exist there. Any other failure throws. */
  fileAt(sha: string, file: string): string | undefined;
};
type Refs = { base: string; head: string };
type Comparator = (compare: Compare, file: string, refs: Refs) => string[] | undefined;

/**
 * The keys outside the dependency maps in which `package.json` differs between the merge base and `head`;
 * `undefined` when unknown (added, deleted, renamed, not JSON), then the file is a plain hit.
 * Throws when a read fails: the caller treats that as unknown too.
 */
const packageJsonKeys: Comparator = (compare, file, refs) => {
  const before = compare.fileAt(refs.base, file);
  const after = compare.fileAt(refs.head, file);
  if (before === undefined || after === undefined) return undefined;
  let a: unknown;
  let b: unknown;
  try {
    a = JSON.parse(before);
    b = JSON.parse(after);
  } catch {
    return undefined;
  }
  const isObject = (v: unknown): v is Record<string, unknown> =>
    !!v && typeof v === 'object' && !Array.isArray(v);
  if (!isObject(a) || !isObject(b)) return undefined;
  return [...new Set([...Object.keys(a), ...Object.keys(b)])]
    .filter((key) => !DEPENDENCY_KEYS.includes(key) && !sameJson(a[key], b[key]))
    .sort();
};
/**
 * A comparator from a strict parser of both sides: the parts outside the allowed entries that differ; `undefined`
 * when unknown (added, deleted, a file the parser does not understand), then the file is a plain hit.
 */
const parsed =
  (keys: (before: string, after: string) => string[]): Comparator =>
  (compare, file, refs) => {
    const before = compare.fileAt(refs.base, file);
    const after = compare.fileAt(refs.head, file);
    if (before === undefined || after === undefined) return undefined;
    try {
      return keys(before, after);
    } catch {
      return undefined;
    }
  };
/** The files with a comparator, by lower-case name: what differs outside the allowed parts, `undefined` when unknown. */
const COMPARATORS: Record<(typeof MANIFESTS)[number], Comparator> = {
  'package.json': packageJsonKeys,
  // outside the dependency entries
  'cargo.toml': parsed(cargoTomlKeys),
  // the top-level parts outside the catalog entries
  'pnpm-workspace.yaml': parsed(pnpmWorkspaceKeys),
  // outside the requirement lists
  'pyproject.toml': parsed(pyprojectTomlKeys),
  // the directives other than `require`
  'go.mod': parsed(goModKeys),
  // outside the `PackageVersion` items
  'directory.packages.props': parsed(directoryPackagesPropsKeys),
};

/** A protected hit: the file and how the reason names it (a manifest with the parts that differ). */
type Hit = { file: string; text: string };

/** The protected hits, a `package.json`, `Cargo.toml`, `pnpm-workspace.yaml`, `pyproject.toml`, `go.mod` or `Directory.Packages.props` that differs only in its dependencies dropped, the others named with their parts. */
function judgeHits(files: string[], compare: Compare, list: string[]): Hit[] {
  const hits = protectedHits(files, list);
  const plain = (file: string): Hit => ({ file, text: file });
  if (
    !hits.some((file) =>
      (MANIFESTS as readonly string[]).includes(path.posix.basename(file.toLowerCase())),
    )
  )
    return hits.map(plain);
  let refs: Refs;
  try {
    refs = compare.refs();
  } catch {
    return hits.map(plain);
  }
  const out: Hit[] = [];
  for (const file of hits) {
    // the case-folded name matches the manifest; the file itself is read under its own name
    const manifest = exceptedManifest(file, list);
    if (!manifest) {
      out.push(plain(file));
      continue;
    }
    let keys: string[] | undefined;
    try {
      keys = COMPARATORS[manifest](compare, file, refs);
    } catch {
      keys = undefined;
    }
    if (keys === undefined) out.push(plain(file));
    else if (keys.length > 0) out.push({ file, text: `${file}: ${keys.join(', ')}` });
  }
  return out;
}

/** A change under `.github/workflows/` (the directory itself too, as a symlink): always merged by a person. */
const isWorkflow = (file: string): boolean => {
  const name = file.toLowerCase();
  return name.startsWith(WORKFLOWS) || name === WORKFLOWS.slice(0, -1);
};

/** At most three names, then `…`. */
const firstThree = (names: string[]): string =>
  `${names.slice(0, 3).join(', ')}${names.length > 3 ? ', …' : ''}`;

/** The changed files of a pull request, or why they could not be read. */
export type ChangedFiles = string[] | { error: string };

/**
 * Reads the changed files up to `GUARD_READS` times: a read that fails once (server load, rate limit) is asked
 * again after `pause`, unless `stopped`. The last error is the answer then.
 */
export async function readChangedFiles(
  read: () => string[],
  { pause, stopped = () => false }: { pause: () => Promise<void>; stopped?: () => boolean },
): Promise<ChangedFiles> {
  for (let attempt = 1; ; attempt++) {
    try {
      return read();
    } catch (error) {
      if (attempt < GUARD_READS && !stopped()) {
        await pause();
        continue;
      }
      return { error: firstLine(error) };
    }
  }
}

export type GuardInput = {
  /** The changed files (`readChangedFiles`); without them the paths are not checked. */
  files?: ChangedFiles;
  /** The two sides of a hit manifest. */
  compare?: Compare;
  /** `deliver.protectedPaths` (`protectedList`). */
  protectedList?: string[];
  /** The risk level of the pull request (`judgeRisk`); without one a person merges, whatever `mergeRisk` says. */
  risk?: string;
  /** The issue accepts its high risk (`Merge: lead`): a level above `mergeRisk` does not hand over. */
  accepted?: boolean;
  /** The highest level that is merged; without it the risk is not checked. */
  mergeRisk?: string;
  /**
   * The issue has a valid ready mark (#1427): the file names of its Technical Notes (`technicalNotes`). Then the
   * level does not hand over (`mergeRisk` and `accepted` are not read), a named protected path passes and a
   * workflow change is always `owner`.
   */
  ready?: { named: Iterable<string> };
  /** The pull request states a level above its issue's (`judgeRisk`); a ready pass carries it as `raised`. */
  raised?: boolean;
};

const NO_COMPARE: Compare = {
  refs: () => {
    throw new Error('no compare');
  },
  fileAt: () => {
    throw new Error('no compare');
  },
};

/**
 * Whether the pull request may be merged as it is now: `pass`, else `owner` with the reason the loop hands over with.
 * Unknown is not safe: changed files that could not be read are `owner` too. Paths are checked before the risk.
 */
export function guardCheck({
  files,
  compare = NO_COMPARE,
  protectedList: list = [],
  risk,
  accepted = false,
  mergeRisk,
  ready,
  raised = false,
}: GuardInput): GateResult {
  if (files !== undefined) {
    if (!Array.isArray(files))
      return {
        result: 'owner',
        reason: `could not read the changed files (${files.error})${HANDS_OFF}`,
        evidence: { error: files.error },
      };
    if (ready) {
      const workflows = files.filter(isWorkflow);
      if (workflows.length > 0)
        return {
          result: 'owner',
          reason: `workflow change (${firstThree(workflows)})${HANDS_OFF}`,
          evidence: { workflows, ready: true },
        };
    }
    let hits: Hit[];
    try {
      hits = judgeHits(files, compare, list);
    } catch (error) {
      // a protected list the matcher cannot read (an entry that is no string): unknown is not safe
      const message = firstLine(error);
      return {
        result: 'owner',
        reason: `could not read the changed files (${message})${HANDS_OFF}`,
        evidence: { error: message },
      };
    }
    if (ready) {
      // the same name match as `check-protected.mts` of `planner`: the file as the Technical Notes write it
      const named = new Set(ready.named);
      const unnamed = hits.filter((hit) => !named.has(hit.file)).map((hit) => hit.text);
      if (unnamed.length > 0)
        return {
          result: 'owner',
          reason: `protected path not named in the ready issue: ${firstThree(unnamed)}${HANDS_OFF}`,
          evidence: { hits: unnamed, ready: true },
        };
    } else if (hits.length > 0) {
      const texts = hits.map((hit) => hit.text);
      return {
        result: 'owner',
        reason: `changes protected paths (${firstThree(texts)})${HANDS_OFF}`,
        evidence: { hits: texts },
      };
    }
  }
  if (ready) {
    // the plan was accepted: no level hands over, only an unknown one (the body breaks the contract)
    if (mergeRisk !== undefined && risk === undefined)
      return {
        result: 'owner',
        reason: `${NO_RISK}${HANDS_OFF}`,
        evidence: { risk: null, ready: true },
      };
    return {
      result: 'pass',
      reason: raised ? `ready issue, risk ${risk} raised above the issue` : 'ready issue',
      evidence: { ready: true, ...(risk && { risk }), ...(raised && { raised: true }) },
    };
  }
  if (mergeRisk !== undefined) {
    if (risk === undefined)
      return {
        result: 'owner',
        reason: `${NO_RISK}${HANDS_OFF}`,
        evidence: { risk: null, mergeRisk },
      };
    if (!accepted && RISK_LEVELS.indexOf(risk) > RISK_LEVELS.indexOf(mergeRisk))
      return {
        result: 'owner',
        reason: `risk ${risk}${HANDS_OFF}`,
        evidence: { risk, mergeRisk },
      };
  }
  return { result: 'pass', reason: 'no protected path, risk within mergeRisk', evidence: {} };
}

// Tests only: the length of one second of waiting, as in the loop.
const TICK_MS = Number(process.env.DELIVER_TICK_MS ?? 1000);

const level = (value: string | undefined, flag: string): string | undefined => {
  if (value !== undefined && !RISK_LEVELS.includes(value))
    throw new UsageError(`${flag} is one of ${RISK_LEVELS.join(', ')}, not "${value}"`);
  return value;
};

/** The project config as the guard reads it: from the merge base of the pull request, never from its head. */
type ProjectConfig = {
  deliver?: { tracker?: unknown; protectedPaths?: string[]; mergeRisk?: unknown };
};
const CONFIG_FILE = '.agents/config.json';

/** The top of the git checkout of the working directory, else the working directory. */
export function checkoutRoot(): string {
  try {
    return execFileSync('git', ['rev-parse', '--show-toplevel'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
  } catch {
    // not a git checkout
    return process.cwd();
  }
}

/**
 * Throws a `UsageError` when `DELIVER_TRACKER_DIR` (tests only) points into the repository at `root`: as in the loop,
 * a tracker from inside the repository would let a merged pull request decide what the gate runs.
 */
export function trackerDirOutside(root: string): void {
  const trackerDir = process.env.DELIVER_TRACKER_DIR;
  if (!trackerDir) return;
  const real = (file: string) => {
    try {
      return realpathSync.native(path.resolve(file));
    } catch {
      return path.resolve(file);
    }
  };
  const rel = path.relative(real(root), real(trackerDir));
  if (!path.isAbsolute(rel) && rel !== '..' && !rel.startsWith(`..${path.sep}`))
    throw new UsageError('DELIVER_TRACKER_DIR must not be inside the repository');
}

/** The tracker reads the ready mark needs (`Tracker.issueMark`). */
type MarkReader = { issueMark?: Tracker['issueMark'] };

/**
 * The Technical Notes names of issue `nr` when it has a valid ready mark (`verifyMark` of `planner`
 * `ready-mark.mts`, #1370), else `undefined`: a tracker without `issueMark`, a missing `planner` skill and a failed
 * read count as no mark, so the guard judges as it does without one.
 */
export async function readyOf(
  tracker: MarkReader,
  nr: number,
): Promise<{ named: string[] } | undefined> {
  if (!tracker.issueMark) return undefined;
  try {
    const { verifyMark } = (await import(
      READY_MARK
    )) as typeof import('../../../planner/scripts/ready-mark.mts');
    const state = tracker.issueMark(nr);
    const refused = () => {
      throw new Error('the guard only reads the ready mark');
    };
    const port = {
      issue: () => state,
      addLabel: refused,
      removeLabel: refused,
      postComment: refused,
      editComment: refused,
    };
    if (verifyMark(port, nr).result !== 'pass') return undefined;
    return { named: [...technicalNotes(state.body).named] };
  } catch {
    return undefined;
  }
}

/** The arguments of the guard CLI; a wrong one throws a `UsageError`. */
export function guardArgs(args: string[]) {
  const { values, positionals } = parseArgs({
    args,
    allowPositionals: true,
    options: {
      head: { type: 'string' },
      'merge-risk': { type: 'string' },
      'paths-only': { type: 'boolean' },
      tracker: { type: 'string' },
      repo: { type: 'string' },
    },
  });
  const [pr, ...rest] = positionals;
  if (!pr || rest.length > 0 || !/^[1-9]\d*$/.test(pr))
    throw new UsageError(
      'usage: guard <pr> [--head <sha>] [--merge-risk <level>] [--paths-only] [--tracker <name>] [--repo <owner/name>]',
    );
  if (values['paths-only'] && values['merge-risk'] !== undefined)
    throw new UsageError('--paths-only judges no risk: no --merge-risk');
  level(values['merge-risk'], '--merge-risk');
  return { pr, values, trackerName: values.tracker ?? 'github' };
}

/**
 * The CLI: loads the tracker (`--tracker`, default github), reads `deliver.protectedPaths` and `deliver.mergeRisk` of
 * the project config at the merge base of the pull request and runs `guardCheck` on its current head. The reviewed
 * pull request never chooses its own guard: a config it changes counts from the next pull request on.
 */
export async function guardCli(args: string[]): Promise<GateResult> {
  const { pr, values, trackerName } = guardArgs(args);

  const root = checkoutRoot();
  trackerDirOutside(root);

  let tracker;
  try {
    tracker = await loadTracker(trackerName, {
      cwd: root,
      base: '',
      selection: {},
      trustAuthors: false,
      ...(values.repo && { repo: values.repo }),
    });
  } catch (error) {
    return { result: 'fail', reason: `tracker: ${firstLine(error)}`, evidence: {} };
  }
  const id = Number(pr);
  const pull = { id, title: '', url: '', branch: '' };
  const owner = (reason: string, evidence: Record<string, unknown>): GateResult => ({
    result: 'owner',
    reason: `${reason}${HANDS_OFF}`,
    evidence: { pr: id, ...evidence },
  });

  // the commit that is judged is the current head of the pull request; another one is not judged
  let refs: Refs;
  try {
    refs = tracker.compareRefs(pull);
  } catch (error) {
    return owner(`could not read the head of the pull request (${firstLine(error)})`, {});
  }
  const head = refs.head;
  if (values.head !== undefined && values.head !== head)
    return owner(`head mismatch: asked for ${values.head}, the pull request is at ${head}`, {
      head,
      askedHead: values.head,
    });

  let config: ProjectConfig;
  try {
    const text = tracker.fileAt(refs.base, CONFIG_FILE);
    config = text === undefined ? {} : (JSON.parse(text) as ProjectConfig);
    if (!config || typeof config !== 'object' || Array.isArray(config))
      throw new Error(`${CONFIG_FILE} is not an object`);
  } catch (error) {
    return owner(`could not read ${CONFIG_FILE} at the base ${refs.base} (${firstLine(error)})`, {
      head,
      base: refs.base,
    });
  }
  const configured = config.deliver?.tracker;
  if (configured !== undefined && configured !== trackerName)
    throw new UsageError(
      `the base config names tracker ${JSON.stringify(configured)}: run with --tracker ${String(configured)}`,
    );
  const mergeRisk = level(
    values['merge-risk'] ?? (config.deliver?.mergeRisk as string | undefined) ?? 'medium',
    '--merge-risk (deliver.mergeRisk)',
  ) as string;

  const files = await readChangedFiles(() => tracker.changedFiles(pull), {
    pause: () => new Promise((done) => setTimeout(done, 5 * TICK_MS)),
  });
  // the issue of the pull request and whether it is ready; an unreadable mark is no mark (today's guard)
  let nr: number | undefined;
  let ready: GuardInput['ready'];
  try {
    nr = issueOfBranch(tracker.pullRequest(id).pull.branch);
  } catch (error) {
    if (!values['paths-only'])
      return owner(`could not read the risk of the pull request (${firstLine(error)})`, { head });
  }
  if (nr) ready = await readyOf(tracker, nr);
  // the risk the pull request states for itself, read while its head is the judged one
  let risk: string | undefined;
  let accepted = false;
  let raised = false;
  if (!values['paths-only']) {
    try {
      const issueBody = nr ? (tracker.issue({ repo: tracker.repo, number: nr })?.body ?? '') : '';
      ({ level: risk, accepted, raised } = judgeRisk(tracker.pullBody(pull), issueBody));
    } catch (error) {
      return owner(`could not read the risk of the pull request (${firstLine(error)})`, { head });
    }
  }
  // a push while the files were read: they may belong to another commit
  let after: string;
  try {
    after = tracker.compareRefs(pull).head;
  } catch (error) {
    return owner(`could not read the head of the pull request (${firstLine(error)})`, { head });
  }
  if (after !== head)
    return owner(`pushed while guarded: judged ${head}, the pull request is at ${after}`, {
      head,
      prHead: after,
    });

  const result = guardCheck({
    files,
    compare: { refs: () => refs, fileAt: (sha, file) => tracker.fileAt(sha, file) },
    protectedList: protectedList(config.deliver?.protectedPaths),
    risk,
    accepted,
    ready,
    raised,
    // before a session only the paths count (the risk is judged at the merge)
    ...(!values['paths-only'] && { mergeRisk }),
  });
  result.evidence = { pr: id, head, base: refs.base, ...result.evidence };
  return result;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await gateMain(guardCli);
}
