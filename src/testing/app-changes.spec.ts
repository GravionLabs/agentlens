import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

/** The `changes` job of app.yml decides with scripts/app-changes.mjs which jobs a run needs (#766). */
const root = resolve(__dirname, "../..");
const script = join(root, "scripts/app-changes.mjs");
const workflow = (name: string) => readFileSync(join(root, ".github/workflows", name), "utf8");

const dirs: string[] = [];
afterEach(() => {
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true });
});

const CONFIG = "src-tauri/tauri.conf.json";
const BUNDLE = "src-tauri/tauri.bundle.conf.json";
const BASE: Record<string, string> = {
  [CONFIG]: JSON.stringify({ version: "1.0.0", app: { windows: [] }, bundle: { active: true } }),
  [BUNDLE]: JSON.stringify({ bundle: { createUpdaterArtifacts: true } }),
};

/** A repository with the files of BASE. */
function repository() {
  const cwd = mkdtempSync(join(tmpdir(), "agentlens-app-changes-"));
  dirs.push(cwd);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
  const commit = (files: Record<string, string>): string => {
    for (const [file, text] of Object.entries(files)) {
      mkdirSync(dirname(join(cwd, file)), { recursive: true });
      writeFileSync(join(cwd, file), text);
    }
    git("add", ".");
    git("commit", "-qm", "change");
    return git("rev-parse", "HEAD");
  };
  const run = (env: Record<string, string>): Record<string, string> =>
    Object.fromEntries(
      execFileSync("node", [script], { cwd, encoding: "utf8", env: { ...process.env, ...env } })
        .trim()
        .split("\n")
        .map((line) => line.split("=") as [string, string]),
    );
  git("init", "-q", "-b", "next");
  commit(BASE);
  return { git, commit, run };
}

/** The jobs of a pull request with these files. */
function ofPullRequest(files: Record<string, string>, branch = "feat/1-x") {
  const { git, commit, run } = repository();
  git("checkout", "-qb", "topic");
  commit(files);
  git("checkout", "-q", "next");
  // Came to the base after the branch: not a change of the pull request.
  commit({ "src-tauri/windows/other.nsh": "x", "src/other.ts": "x" });
  git("merge", "-q", "--no-ff", "-m", "merge", "topic");
  return run({ EVENT: "pull_request", HEAD_REF: branch });
}

describe("the jobs of a pull request", () => {
  it.each([
    "src-tauri/windows/hooks.nsh",
    "scripts/stage-sidecars.ps1",
    ".github/workflows/windows-installer.yml",
  ])("build the installer for %s", (file) => {
    expect(ofPullRequest({ [file]: "x" })["windows"]).toBe("true");
  });

  it("build it for the part bundle of the configuration, and for no other part", () => {
    const { version, app } = JSON.parse(BASE[CONFIG]);
    const of = (config: object) => ofPullRequest({ [CONFIG]: JSON.stringify(config) });
    expect(of({ version, app, bundle: { active: false } })["windows"]).toBe("true");
    expect(of({ version: "1.1.0", app: {}, bundle: { active: true } })).toEqual({
      app: "true",
      windows: "false",
    });
    expect(ofPullRequest({ [BUNDLE]: JSON.stringify({ bundle: {} }) })["windows"]).toBe("true");
    expect(ofPullRequest({ [BUNDLE]: `${BASE[BUNDLE]}\n` })["windows"]).toBe("false");
  });

  it.each(["release/next", "partition/release-3-1"])(
    "build no installer for the release pull request (%s)",
    (branch) => {
      const files = { "src-tauri/windows/hooks.nsh": "x" };
      expect(ofPullRequest(files, branch)).toEqual({ app: "true", windows: "false" });
    },
  );

  it.each([
    ["src/app/app.ts", "true"],
    ["src-tauri/src/lib.rs", "true"],
    ["crates/agentlens-core/src/lib.rs", "true"],
    ["scripts/app-changes.mjs", "true"],
    ["pnpm-lock.yaml", "true"],
    ["docs/releasing.md", "false"],
    ["raycast/src/agentlens.ts", "false"],
    ["crates/agentlens-cli/src/main.rs", "false"],
  ])("test the app for %s: %s", (file, app) => {
    expect(ofPullRequest({ [file]: "x" })).toEqual({ app, windows: "false" });
  });
});

describe("the jobs of the other events", () => {
  it("are all of them for a run by hand, and never the installer for a push", () => {
    const { commit, run } = repository();
    commit({ "src-tauri/windows/hooks.nsh": "x" });
    expect(run({ EVENT: "workflow_dispatch" })).toEqual({ app: "true", windows: "true" });
    expect(run({ EVENT: "push" })).toEqual({ app: "true", windows: "false" });
  });
});

describe("the workflows", () => {
  it("fail the changes job, and so the check app, when the script fails", () => {
    expect(workflow("app.yml")).toMatch(
      /^ {8}shell: bash\n {8}run: node scripts\/app-changes\.mjs \| tee/m,
    );
  });

  it("handle the label outside of app.yml, which reports the required check", () => {
    expect(workflow("app.yml")).not.toContain("labeled");
    const installer = workflow("windows-installer.yml");
    expect(installer).toMatch(/^ {2}pull_request:\n {4}types: \[labeled\]\n/m);
    expect(installer).toContain(
      "    if: github.event.action != 'labeled' || github.event.label.name == 'build:installers'\n",
    );
    expect(installer).toMatch(/^ {2}group: .*-\$\{\{ github\.event\.label\.name \}\}$/m);
  });

  it("test the installer before the release is built", () => {
    expect(workflow("release.yml")).toMatch(
      /^ {2}windows-installer:\n(?: {4}.*\n)* {4}uses: \.\/\.github\/workflows\/windows-installer\.yml /m,
    );
    expect(workflow("release.yml")).toMatch(/^ {2}release:\n {4}needs: windows-installer\n/m);
  });
});
