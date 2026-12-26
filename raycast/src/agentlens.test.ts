import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";
import costSample from "../../src/app/core/samples/cost.json";
import skillsSample from "../../src/app/core/samples/skills.json";
import unusedSample from "../../src/app/core/samples/unused.json";
import {
  AgentlensError,
  type AgentlensErrorKind,
  DOWNLOAD_URL,
  errorMarkdown,
  type ProcessResult,
  readEnvelope,
  RELEASE_URL,
  resolveBinary,
  runAgentlens,
  runProcess,
  type System,
} from "./agentlens";
import type { CostReport, SkillReport, UnusedReport } from "./types";

const preferences = vi.hoisted(() => ({ agentlensPath: undefined as string | undefined }));
vi.mock("@raycast/api", () => ({ getPreferenceValues: () => preferences }));

const BINARY = "/home/dev/.local/bin/agentlens";
const SNAPSHOT = new URL(
  "../../crates/agentlens-core/tests/it/snapshots/it__output_contract__cost_by_session.snap",
  import.meta.url,
);

function machine(files: string[], overrides: Partial<System> = {}): System {
  return {
    platform: "darwin",
    env: { PATH: "/usr/bin:/bin" },
    home: "/home/dev",
    isExecutable: async (file) => files.includes(file),
    ...overrides,
  };
}

const exited = (stdout: string, exitCode: number | null = 0, stderr = ""): ProcessResult => ({
  status: "exited",
  exitCode,
  stdout,
  stderr,
});
const envelope = (data: unknown, schema_version: unknown = 2) =>
  JSON.stringify({ schema_version, data });

/** A machine with `agentlens` installed that answers with `result`. */
function answering(result: ProcessResult) {
  return { run: vi.fn(async () => result), system: machine([BINARY]) };
}

async function failure(promise: Promise<unknown>): Promise<AgentlensError> {
  const error = await promise.then(
    () => undefined,
    (reason: unknown) => reason,
  );
  expect(error).toBeInstanceOf(AgentlensError);
  return error as AgentlensError;
}

beforeEach(() => {
  preferences.agentlensPath = undefined;
});

describe("resolveBinary", () => {
  it("takes the preference before PATH, with ~ as the home directory", async () => {
    const system = machine(["/opt/agentlens", "/usr/bin/agentlens", BINARY]);
    expect(await resolveBinary(" /opt/agentlens ", system)).toBe("/opt/agentlens");
    expect(await resolveBinary("~/.local/bin/agentlens", system)).toBe(BINARY);
  });

  it("does not fall back to another binary when the preference names none", async () => {
    const error = await failure(resolveBinary("/opt/agentlens", machine([BINARY])));
    expect(error.kind).toBe("not-found");
    expect(error.message).toContain("/opt/agentlens");
  });

  it("takes PATH, in its order, before the install locations", async () => {
    const system = machine(["/b/agentlens", "/a/agentlens", BINARY], {
      env: { PATH: "relative::/none:/a:/b" },
    });
    expect(await resolveBinary("", system)).toBe("/a/agentlens");
  });

  it.each<[string, Partial<System>, string]>([
    ["macOS", {}, BINARY],
    ["Linux (AppImage)", { platform: "linux", env: {} }, BINARY],
    ["Linux (packages)", { platform: "linux", env: {} }, "/usr/bin/agentlens"],
    [
      "Windows",
      {
        platform: "win32",
        home: "C:\\Users\\dev",
        env: { PATH: "C:\\Windows", LOCALAPPDATA: "D:\\Local" },
      },
      "D:\\Local\\AgentLens\\agentlens.exe",
    ],
    [
      "Windows without LOCALAPPDATA",
      { platform: "win32", home: "C:\\Users\\dev", env: {} },
      "C:\\Users\\dev\\AppData\\Local\\AgentLens\\agentlens.exe",
    ],
  ])("finds the install location on %s", async (_name, system, file) => {
    expect(await resolveBinary(undefined, machine([file], system))).toBe(file);
  });

  it("splits PATH on Windows at the semicolon", async () => {
    const system = machine(["D:\\tools\\agentlens.exe"], {
      platform: "win32",
      env: { PATH: "C:\\Windows;D:\\tools" },
    });
    expect(await resolveBinary(undefined, system)).toBe("D:\\tools\\agentlens.exe");
  });

  it("names the places it looked at when there is no binary", async () => {
    const error = await failure(resolveBinary(undefined, machine([])));
    expect(error.kind).toBe("not-found");
    expect(error.message).toContain(BINARY);
  });

  it.skipIf(process.platform === "win32")("accepts only executable files", async () => {
    const dir = await mkdtemp(path.join(tmpdir(), "agentlens-raycast-"));
    try {
      const file = path.join(dir, "agentlens");
      await writeFile(file, "");
      await chmod(file, 0o644);
      expect((await failure(resolveBinary(file))).kind).toBe("not-found");
      expect((await failure(resolveBinary(dir))).kind).toBe("not-found");
      await chmod(file, 0o755);
      expect(await resolveBinary(file)).toBe(file);
    } finally {
      await rm(dir, { recursive: true });
    }
  });
});

describe("runAgentlens", () => {
  it("passes the arguments, the envelope flag and the timeout", async () => {
    const options = answering(exited(envelope(unusedSample.data)));
    await runAgentlens(["unused", "--days", "7"], options);
    const args = ["unused", "--days", "7", "--format", "json", "--envelope"];
    expect(options.run).toHaveBeenLastCalledWith(BINARY, args, 60_000);
    await runAgentlens(["unused"], { ...options, timeoutMs: 5 });
    expect(options.run).toHaveBeenLastCalledWith(BINARY, expect.anything(), 5);
  });

  it("runs the binary of the preference", async () => {
    preferences.agentlensPath = "/opt/agentlens";
    const run = vi.fn(async () => exited(envelope(unusedSample.data)));
    await runAgentlens(["unused"], { run, system: machine(["/opt/agentlens", BINARY]) });
    expect(run).toHaveBeenCalledWith("/opt/agentlens", expect.anything(), expect.anything());
  });

  // The typed constants make the compiler check the samples against `types.ts`.
  it("returns the cost report of the sample", async () => {
    const sample: CostReport = costSample.data.report;
    const report = await runAgentlens(["cost"], answering(exited(envelope(sample))));
    expect(report).toEqual(sample);
    expect(report.rows.map((row) => row.key)).toEqual(["claude-test-1", "model-a"]);
    expect(report.total).toMatchObject({ requests: 4, unpriced_requests: 1, premium_requests: 1 });
    expect(report.sessions).toBeUndefined();
  });

  it("returns the skill report of the sample", async () => {
    const sample: SkillReport = skillsSample.data.report;
    const report = await runAgentlens(["skills"], answering(exited(envelope(sample))));
    expect(report.skills[0]).toMatchObject({
      name: "demo",
      load: { count: 0, measured: true },
      baseline: { tokens: { count: 24, measured: false } },
      carry: { tokens: { count: 0, measured: false } },
    });
  });

  it("returns the unused report of the sample", async () => {
    const sample: UnusedReport = unusedSample.data;
    const report = await runAgentlens(["unused"], answering(exited(envelope(sample))));
    expect(report.items[0]).toMatchObject({
      kind: "skill",
      name: "demo",
      overhead_tokens: { count: 18, measured: false },
    });
  });

  it("returns the sessions of the snapshot of `cost --by session`", async () => {
    const text = await readFile(SNAPSHOT, "utf8");
    const { schema_version, data } = JSON.parse(text.slice(text.indexOf("\n{")));
    const output = envelope(data.report, schema_version);
    const report = await runAgentlens(["cost", "--by", "session"], answering(exited(output)));
    expect(report.sessions).toHaveLength(report.rows.length);
    expect(report.sessions).toContainEqual(
      expect.objectContaining({
        source: "claude-code",
        session: "typed_skill",
        project: "/work/demo",
        duration_ms: 180000,
        requests: 1,
        main_requests: 1,
        peak_context: 110,
        unpriced_requests: 1,
        subagent_usd: 0,
      }),
    );
  });

  it("accepts unknown fields and unknown enumeration values", async () => {
    const data = {
      sessions: 1,
      new_field: true,
      items: [{ ...unusedSample.data.items[0], kind: "hook", clients: ["new-client"] }],
    };
    const output = JSON.stringify({ schema_version: 2, generated_at: "now", data });
    expect(await runAgentlens(["unused"], answering(exited(output)))).toEqual(data);
  });

  it.each<[string, ProcessResult, AgentlensErrorKind, string]>([
    [
      "an exit code other than 0",
      exited("", 1, "error: no price file"),
      "failed",
      "error: no price file",
    ],
    ["an end by a signal", exited("", null), "failed", "ended by a signal"],
    [
      "a start that fails",
      { status: "error", code: "EACCES", message: "spawn EACCES" },
      "failed",
      "EACCES",
    ],
    [
      "a file that is gone",
      { status: "error", code: "ENOENT", message: "spawn ENOENT" },
      "not-found",
      BINARY,
    ],
    ["a timeout", { status: "timeout", stderr: "" }, "timeout", "within 60 s"],
    ["output that is not JSON", exited("SOURCE  COST"), "invalid-output", "not JSON"],
    [
      "a release without --envelope",
      exited("", 2, "error: unexpected argument '--envelope' found\n\nUsage: agentlens cost"),
      "agentlens-outdated",
      "Please update AgentLens",
    ],
    [
      "another argument that is rejected",
      exited("", 2, "error: unexpected argument '--by' found"),
      "failed",
      "'--by'",
    ],
  ])("reports %s", async (_name, result, kind, text) => {
    const error = await failure(runAgentlens(["cost"], answering(result)));
    expect(error.kind).toBe(kind);
    expect(errorMarkdown(error)).toContain(text);
  });

  it("reports a missing binary without running anything", async () => {
    const run = vi.fn();
    const error = await failure(runAgentlens(["cost"], { run, system: machine([]) }));
    expect(error.kind).toBe("not-found");
    expect(run).not.toHaveBeenCalled();
  });
});

describe("readEnvelope", () => {
  const kindOf = (output: string) => {
    try {
      readEnvelope(output);
    } catch (error) {
      return (error as AgentlensError).kind;
    }
  };

  it("returns the data of schema version 2", () => {
    expect(readEnvelope(envelope({ rows: [] }))).toEqual({ rows: [] });
  });

  it("asks for the update that helps for another version", () => {
    expect(kindOf(envelope({}, 3))).toBe("extension-outdated");
    expect(kindOf(envelope({}, 1))).toBe("agentlens-outdated");
  });

  it.each(["", "null", "[]", '{"rows":[]}', '{"schema_version":2}', envelope({}, "2")])(
    "does not read %j as a report",
    (output) => {
      expect(kindOf(output)).toBe("invalid-output");
    },
  );
});

describe("errorMarkdown", () => {
  it("shows the title, the stderr text and both links", () => {
    const text = errorMarkdown(
      new AgentlensError("failed", "Exit code 1.", "line 1\n```\nline 3\n"),
    );
    expect(text).toContain("# AgentLens failed\n\nExit code 1.");
    expect(text).toContain("    line 1\n    ```\n    line 3\n\n");
    expect(text).toContain(RELEASE_URL);
    expect(text).toContain(DOWNLOAD_URL);
  });

  it("shows an error that does not come from the runner", () => {
    expect(errorMarkdown(new TypeError("boom"))).toContain("boom");
  });
});

// Node stands in for `agentlens`.
describe("runProcess", () => {
  const node = (script: string, timeoutMs = 30_000) =>
    runProcess(process.execPath, ["-e", script], timeoutMs);

  it("returns the output and the exit code", async () => {
    expect(await node("console.log('out'); console.error('err')")).toEqual(
      exited("out\n", 0, "err\n"),
    );
    expect(await node("console.error('err'); process.exit(3)")).toEqual(exited("", 3, "err\n"));
  });

  it("returns an output larger than the default buffer of Node", async () => {
    const result = await node("process.stdout.write('x'.repeat(3 * 1024 * 1024))");
    expect(result.status === "exited" && result.stdout.length).toBe(3 * 1024 * 1024);
  });

  it("ends the process at the timeout", async () => {
    expect((await node("setInterval(() => {}, 1000)", 200)).status).toBe("timeout");
  });

  it("reports a program that does not exist", async () => {
    expect(await runProcess("/nonexistent/agentlens", [], 1000)).toMatchObject({
      status: "error",
      code: "ENOENT",
    });
  });
});
