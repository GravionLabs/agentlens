import { execFileSync } from "node:child_process";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { hasWindowsCode, lastGreen } from "../../scripts/app-changes.mjs";

/** The `changes` job of app.yml decides with scripts/app-changes.mjs which jobs a run needs (#766, #767). */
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
      windows_code: "false",
    });
    expect(ofPullRequest({ [BUNDLE]: JSON.stringify({ bundle: {} }) })["windows"]).toBe("true");
    expect(ofPullRequest({ [BUNDLE]: `${BASE[BUNDLE]}\n` })["windows"]).toBe("false");
  });

  it.each(["release/next", "partition/release-3-1"])(
    "build no installer for the release pull request (%s)",
    (branch) => {
      const files = { "src-tauri/windows/hooks.nsh": "x" };
      expect(ofPullRequest(files, branch)).toEqual({
        app: "true",
        windows: "false",
        windows_code: "false",
      });
    },
  );

  it.each([
    ["src/app/app.ts", "true"],
    ["src-tauri/src/lib.rs", "true"],
    ["crates/agentlens-core/src/lib.rs", "true"],
    ["scripts/app-changes.mjs", "true"],
    ["scripts/screenshots/app.mjs", "true"],
    ["e2e/baseline.json", "true"],
    ["pnpm-lock.yaml", "true"],
    ["docs/releasing.md", "false"],
    ["raycast/src/agentlens.ts", "false"],
    ["crates/agentlens-cli/src/main.rs", "false"],
  ])("test the app for %s: %s", (file, app) => {
    expect(ofPullRequest({ [file]: "x" })).toEqual({
      app,
      windows: "false",
      windows_code: "false",
    });
  });
});

describe("the Windows check of a pull request (#717)", () => {
  const FILE = "crates/agentlens-core/src/cli_tools/user_path.rs";
  const WINDOWS = "#[cfg(windows)]\nmod registry;\n";

  it.each([
    [FILE, WINDOWS],
    ["crates/agentlens-cli/src/commands/mcp_setup.rs", "const B: bool = cfg!(windows);"],
    ["crates/agentlens-mcp/tests/it/server.rs", '#[cfg(target_os = "windows")]\nfn t() {}'],
    ["crates/agentlens-core/Cargo.toml", "[target.'cfg(windows)'.dependencies]\n"],
  ])("runs for %s", (file, text) => {
    expect(ofPullRequest({ [file]: text })["windows_code"]).toBe("true");
  });

  it.each([
    ["crates/agentlens-core/src/lib.rs", "#[cfg(unix)]\nfn f() {}"],
    ["docs/windows.md", WINDOWS],
    ["src-tauri/windows/hooks.nsh", "x"],
  ])("does not run for %s", (file, text) => {
    expect(ofPullRequest({ [file]: text })["windows_code"]).toBe("false");
  });

  it("runs when the Windows-only code is removed, or its file, also for a release", () => {
    for (const change of ["edit", "delete"]) {
      const { git, commit, run } = repository();
      commit({ [FILE]: WINDOWS });
      git("checkout", "-qb", "topic");
      if (change === "delete") git("rm", "-q", FILE);
      commit(change === "edit" ? { [FILE]: "fn f() {}\n" } : {});
      git("checkout", "-q", "next");
      git("merge", "-q", "--no-ff", "-m", "merge", "topic");
      const jobs = run({ EVENT: "pull_request", HEAD_REF: "release/next" });
      expect(jobs["windows_code"]).toBe("true");
    }
  });

  it("knows the conditions that hold on Windows", () => {
    for (const text of [
      "#[cfg(not(unix))]",
      '#[cfg(any(\n    target_os = "macos",\n    windows\n))]',
      "#[cfg_attr(windows, ignore)]",
    ]) {
      expect(hasWindowsCode(text), text).toBe(true);
    }
    for (const text of [
      '#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]',
      "#[cfg(unix)]\nfn windows() {}",
      "let windows = 2;",
    ]) {
      expect(hasWindowsCode(text), text).toBe(false);
    }
  });

  it("needs no application crate: it has no Windows-only code", () => {
    const files = ["src-tauri/src", "src-tauri/tests"].flatMap((dir) =>
      readdirSync(join(root, dir), { recursive: true, encoding: "utf8" })
        .filter((file) => file.endsWith(".rs"))
        .map((file) => join(dir, file)),
    );
    expect(files).not.toEqual([]);
    for (const file of [...files, "src-tauri/build.rs", "src-tauri/Cargo.toml"]) {
      expect(hasWindowsCode(readFileSync(join(root, file), "utf8")), file).toBe(false);
    }
  });
});

describe("the jobs of a push to release/next (#767)", () => {
  const green = (head_sha: string, event = "push", head_branch = "release/next") => ({
    conclusion: "success",
    event,
    head_branch,
    head_sha,
  });

  /** The jobs of a push of HEAD; `runs`: what `gh` answers, undefined when it fails. */
  const push = ({ run }: ReturnType<typeof repository>, runs?: object[]) => {
    const bin = mkdtempSync(join(tmpdir(), "agentlens-gh-"));
    dirs.push(bin);
    writeFileSync(join(bin, "answer"), JSON.stringify({ workflow_runs: runs }));
    writeFileSync(
      join(bin, "gh"),
      runs ? `#!/bin/sh\ncat '${join(bin, "answer")}'\n` : "#!/bin/sh\nexit 1\n",
    );
    chmodSync(join(bin, "gh"), 0o755);
    return run({
      EVENT: "push",
      REF: "refs/heads/release/next",
      GITHUB_REPOSITORY: "GravionLabs/agentlens",
      PATH: `${bin}:${process.env["PATH"]}`,
    });
  };

  it("test a change whose own run was cancelled: the difference starts at the last green commit", () => {
    const repo = repository();
    const tested = repo.commit({ "docs/a.md": "1" });
    repo.commit({ "src/app/app.ts": "changed, its run was cancelled" });
    repo.commit({ "docs/a.md": "2" });
    expect(push(repo, [green(tested)])).toEqual({
      app: "true",
      windows: "false",
      windows_code: "false",
    });
  });

  it("leave the app out when only other files changed since the last green commit", () => {
    const repo = repository();
    repo.commit({ "src/app/app.ts": "1" });
    const tested = repo.commit({ "docs/a.md": "1" });
    repo.commit({ "docs/a.md": "2" });
    repo.commit({ "raycast/src/agentlens.ts": "1", "src-tauri-notes.md": "1" });
    expect(push(repo, [green(tested)])).toEqual({
      app: "false",
      windows: "false",
      windows_code: "false",
    });
  });

  it("test the app when it was moved away", () => {
    const repo = repository();
    const tested = repo.commit({ "src/app/app.ts": "a file that only moves" });
    repo.git("mv", "src/app/app.ts", "app.ts");
    repo.commit({});
    expect(push(repo, [green(tested)])["app"]).toBe("true");
  });

  it("are all of them without a green ancestor, or when the runs cannot be read", () => {
    const repo = repository();
    const { git, commit } = repo;
    git("checkout", "-qb", "elsewhere");
    const other = commit({ "docs/b.md": "1" });
    git("checkout", "-q", "next");
    commit({ "docs/a.md": "1" });
    expect(push(repo, [green(other)])["app"]).toBe("true");
    expect(push(repo, [])["app"]).toBe("true");
    expect(push(repo, undefined)["app"]).toBe("true");
  });

  it("take the newest green push or run by hand of the same branch", () => {
    const commits = ["e", "d", "c", "b", "a"];
    const start = (...runs: ReturnType<typeof green>[]) => lastGreen(runs, commits, "release/next");
    expect(start(green("a"), green("c"), green("b"))).toBe("c");
    expect(start(green("a"), green("b", "workflow_dispatch"))).toBe("b");
    expect(start(green("a"), { ...green("d"), conclusion: "cancelled" })).toBe("a");
    // The release pull request compares with main.
    expect(start(green("a"), green("d", "pull_request"))).toBe("a");
    expect(start(green("a"), green("d", "push", "release/0.9"))).toBe("a");
    expect(start(green("x"))).toBeUndefined();
  });
});

describe("the jobs of the other events", () => {
  it("are all of them for a run by hand, and those of the app for a push to main", () => {
    const { commit, run } = repository();
    commit({ "src-tauri/windows/hooks.nsh": "x" });
    expect(run({ EVENT: "workflow_dispatch", REF: "refs/heads/release/next" })).toEqual({
      app: "true",
      windows: "true",
      windows_code: "true",
    });
    expect(run({ EVENT: "push", REF: "refs/heads/main" })).toEqual({
      app: "true",
      windows: "false",
      windows_code: "false",
    });
  });
});

describe("the workflows", () => {
  it("fail the changes job, and so the check app, when the script fails", () => {
    expect(workflow("app.yml")).toMatch(
      /^ {8}shell: bash\n {8}run: node scripts\/app-changes\.mjs \| tee/m,
    );
  });

  it("report the Windows check through the required check app", () => {
    const app = workflow("app.yml");
    expect(app).toMatch(
      /^ {2}windows-code:\n(?: {4}.*\n)*? {4}if: .*outputs\.windows_code == 'true'\n/m,
    );
    expect(app).toMatch(/^ {2}app:\n(?: {4}.*\n)*? {4}needs: \[.*\bwindows-code\]\n/m);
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
