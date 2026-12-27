// The `changes` job of .github/workflows/app.yml: which jobs a run needs.
//
//   node scripts/app-changes.mjs     prints `app=<boolean>` and `windows=<boolean>` for $GITHUB_OUTPUT
//
// EVENT, HEAD_REF: the event and the branch of the pull request.
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

/** What the frontend and the application crate are made of. */
const app =
  /^(package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml|angular\.json|tsconfig[^/]*\.json|eslint\.config\.mjs|stylelint\.config\.mjs|scripts\/lint\/.*|scripts\/app-changes\.mjs|\.oxlintrc\.json|\.oxfmtrc\.json|vitest\.[^/]*|src\/.*|src-tauri\/.*|crates\/agentlens-core\/.*|\.github\/workflows\/(app|windows-installer|release)\.yml)$/;

/** What the Windows installer is made of, and its test. */
const installer =
  /^(src-tauri\/windows\/.*|scripts\/stage-sidecars\.ps1|\.github\/workflows\/windows-installer\.yml)$/;
/** Of these only the part `bundle` is about the installer, not the version or a window. */
const configs = ["src-tauri/tauri.conf.json", "src-tauri/tauri.bundle.conf.json"];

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

/** The release pull request holds everything since the last release; release.yml tests its installer. */
const isRelease = (branch) => branch === "release/next" || branch.startsWith("partition/release-");

function main({ EVENT, HEAD_REF = "" }) {
  if (EVENT === "workflow_dispatch") return { app: true, windows: true };
  if (EVENT !== "pull_request") return { app: true, windows: false };
  const git = (...args) =>
    execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  const at = (commit) => (file) => {
    try {
      return git("show", `${commit}:${file}`);
    } catch {
      return undefined;
    }
  };
  // The checkout of a pull request is its merge commit; a moved file counts with both names.
  const files = git("diff", "--name-only", "--no-renames", "HEAD^1", "HEAD").split("\n");
  return {
    app: changesApp(files),
    windows: !isRelease(HEAD_REF) && changesInstaller(files, at("HEAD^1"), at("HEAD")),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const [name, value] of Object.entries(main(process.env))) console.log(`${name}=${value}`);
}
