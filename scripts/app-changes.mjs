// The `changes` job of .github/workflows/app.yml: which jobs a run needs.
//
//   node scripts/app-changes.mjs     prints `app=`, `windows=` (the installer) and `windows_code=<boolean>`
//                                    for $GITHUB_OUTPUT
//
// EVENT, HEAD_REF: the event and the branch of the pull request. REF, GITHUB_REPOSITORY and GH_TOKEN: for a push to a
// release branch, whose difference starts at the last commit that was tested green (`lastGreen`).
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

/** What the frontend and the application crate are made of. */
const app =
  /^(package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml|angular\.json|tsconfig[^/]*\.json|eslint\.config\.mjs|stylelint\.config\.mjs|scripts\/lint\/.*|scripts\/screenshots(\.mjs|\/.*)|e2e\/.*|scripts\/app-changes\.mjs|\.oxlintrc\.json|\.oxfmtrc\.json|vitest\.[^/]*|src\/.*|src-tauri\/.*|crates\/agentlens-core\/.*|\.github\/workflows\/(app|windows-installer|release)\.yml)$/;

/** What the Windows installer is made of, and its test. */
const installer =
  /^(src-tauri\/windows\/.*|scripts\/stage-sidecars\.ps1|\.github\/workflows\/windows-installer\.yml)$/;
/** Of these only the part `bundle` is about the installer, not the version or a window. */
const configs = ["src-tauri/tauri.conf.json", "src-tauri/tauri.bundle.conf.json"];

/**
 * The rule for the Windows check of a pull request (job `windows-code`: clippy and tests of the CLI crates on Windows,
 * #717), the one place for it: a changed Rust file or Cargo.toml that has a condition on `windows` (or `not(unix)`)
 * before or after the change. It reads the content, so a new file with such code needs no entry here. A module that is
 * Windows-only must have such a condition in its own file, not only at its `mod` line.
 *
 * Not covered: the installer files (src-tauri/windows), which `installer` above tests, and the application crate, which
 * has no Windows-only code; a test in src/testing/app-changes.spec.ts fails when it gets some.
 */
const windowsSource = /(\.rs|(^|\/)Cargo\.toml)$/;
const windowsCondition = /\bcfg(_attr)?!?\s*\([^;{}\]]*?(\bwindows\b|\bnot\(\s*unix\s*\))/;

/** Whether the text of a file has Windows-only code; the subsystem of a release build is none. */
export const hasWindowsCode = (text = "") =>
  windowsCondition.test(text.replaceAll(/windows_subsystem\s*=\s*"windows"/g, ""));

const bundle = (json) => JSON.stringify(json ? JSON.parse(json).bundle : undefined);

/** Whether the changed files concern the app. */
export const changesApp = (files) => files.some((file) => app.test(file));

/** Whether they concern the installer; `before` and `after` read a file at the two commits (undefined: not there). */
export const changesInstaller = (files, before, after) =>
  files.some(
    (file) =>
      installer.test(file) ||
      (configs.includes(file) && bundle(before(file)) !== bundle(after(file))),
  );

/** Whether they concern Windows-only code; `before` and `after` as for `changesInstaller`. */
export const changesWindowsCode = (files, before, after) =>
  files.some(
    (file) =>
      windowsSource.test(file) && (hasWindowsCode(before(file)) || hasWindowsCode(after(file))),
  );

/** The release pull request holds everything since the last release; release.yml tests its installer. */
const isRelease = (branch) => branch === "release/next" || branch.startsWith("partition/release-");

/**
 * The commit a push to `branch` is compared with: the newest of `commits` (HEAD and its ancestors, newest first) whose
 * run of app.yml ended green; undefined without one. Not the commit before the push: when its run was cancelled by this
 * one or ended red, its change would stay untested. A green run covers its commit, because what it skipped had not
 * changed since the green run before it. A run of the release pull request has the same branch, but compares with
 * `main`, so it does not count. The same rule: GravionLabs/poimen#2750, GravionLabs/partition#1076.
 */
export function lastGreen(runs, commits, branch) {
  const green = new Set(
    runs
      .filter((run) => run.conclusion === "success" && run.head_branch === branch)
      .filter((run) => run.event === "push" || run.event === "workflow_dispatch")
      .map((run) => run.head_sha),
  );
  return commits.find((commit) => green.has(commit));
}

const git = (...args) =>
  execFileSync("git", args, {
    encoding: "utf8",
    maxBuffer: 1 << 28,
    stdio: ["ignore", "pipe", "ignore"],
  });
/** The files that differ from HEAD; a moved file counts with both names. */
const changedSince = (commit) =>
  git("diff", "--name-only", "--no-renames", commit, "HEAD").split("\n");

/** A push to a release branch: the app when it changed since the last green run, or when that is not known. */
function appOfPush(branch, repository) {
  let base;
  try {
    const query = `branch=${encodeURIComponent(branch)}&status=success&per_page=100`;
    const answer = execFileSync(
      "gh",
      ["api", `repos/${repository}/actions/workflows/app.yml/runs?${query}`],
      { encoding: "utf8", maxBuffer: 1 << 28 },
    );
    const commits = git("rev-list", "--topo-order", "HEAD").trim().split("\n");
    base = lastGreen(JSON.parse(answer).workflow_runs, commits, branch);
  } catch (error) {
    console.error(`::warning::could not read the runs of ${branch}: ${String(error)}`);
  }
  console.error(`compared with: ${base ?? "nothing, everything runs"}`);
  return base === undefined || changesApp(changedSince(base));
}

function main({ EVENT, HEAD_REF = "", REF = "", GITHUB_REPOSITORY }) {
  if (EVENT === "workflow_dispatch") return { app: true, windows: true, windows_code: true };
  if (EVENT === "push" && REF.startsWith("refs/heads/release/")) {
    const app = appOfPush(REF.slice("refs/heads/".length), GITHUB_REPOSITORY);
    return { app, windows: false, windows_code: false };
  }
  if (EVENT !== "pull_request") return { app: true, windows: false, windows_code: false };
  const at = (commit) => (file) => {
    try {
      return git("show", `${commit}:${file}`);
    } catch {
      return undefined;
    }
  };
  // The checkout of a pull request is its merge commit.
  const files = changedSince("HEAD^1");
  return {
    app: changesApp(files),
    windows: !isRelease(HEAD_REF) && changesInstaller(files, at("HEAD^1"), at("HEAD")),
    // Also for the release pull request: release.yml runs no clippy and no tests on Windows.
    windows_code: changesWindowsCode(files, at("HEAD^1"), at("HEAD")),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const [name, value] of Object.entries(main(process.env))) console.log(`${name}=${value}`);
}
