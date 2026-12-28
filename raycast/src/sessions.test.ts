import { readFile } from "node:fs/promises";
import { describe, expect, it } from "vitest";
import {
  filterBySource,
  githubIssueUrl,
  isPeriod,
  sessionItem,
  sinceArgument,
  sourcesOf,
} from "./sessions";
import type { CostReport, SessionCost } from "./types";

const SNAPSHOT = new URL(
  "../../crates/agentlens-core/tests/it/snapshots/it__output_contract__cost_by_session.snap",
  import.meta.url,
);

async function snapshotSessions(): Promise<SessionCost[]> {
  const text = await readFile(SNAPSHOT, "utf8");
  const report: CostReport = JSON.parse(text.slice(text.indexOf("\n{"))).data.report;
  return report.sessions!;
}

async function snapshotSession(id: string): Promise<SessionCost> {
  return (await snapshotSessions()).find((session) => session.session === id)!;
}

const details = (session: SessionCost) =>
  Object.fromEntries(sessionItem(session).details.map(({ label, value }) => [label, value]));

describe("sessionItem", () => {
  it("shows an estimated cost with a tilde and the folder of the project", async () => {
    const session = await snapshotSession("cache_expiry");
    expect(sessionItem(session)).toMatchObject({
      id: "claude-code:cache_expiry",
      title: "demo",
      accessories: ["claude-code", "32m", "~$0.27"],
      keywords: ["/work/demo", "demo"],
    });
    expect(details(session)).toMatchObject({
      Requests: "3",
      "Main-Thread Requests": "3",
      "Peak Context": "20,600",
      Input: "300",
      Output: "150",
      "Cache Read": "20,000",
      "Cache Write": "41,000",
      Models: "claude-opus-4-8",
      "Subagent Share": "0%",
    });
    expect(details(session).Started).toMatch(/^2026-10-0\d \d\d:\d\d$/);
  });

  it("shows n/a for the cost and the share of a session without a priced request", async () => {
    const session = await snapshotSession("typed_skill");
    expect(sessionItem(session).accessories).toEqual(["claude-code", "3m", "n/a"]);
    expect(details(session)["Subagent Share"]).toBe("n/a");
  });

  it("shows n/a, never 0, for what is missing", async () => {
    const session = {
      ...(await snapshotSession("cache_expiry")),
      project: null,
      started_at: null,
      duration_ms: null,
      models: [],
    };
    expect(sessionItem(session)).toMatchObject({
      title: "cache_expiry",
      accessories: ["claude-code", "n/a", "~$0.27"],
      keywords: [],
    });
    expect(details(session)).toMatchObject({
      Project: "n/a",
      Started: "n/a",
      Duration: "n/a",
      Models: "n/a",
    });
  });

  it("shows no duration and peak context of a session that did not end in the period", async () => {
    const session = { ...(await snapshotSession("cache_expiry")), ended_in_period: false };
    expect(sessionItem(session).accessories).toEqual(["claude-code", "n/a", "~$0.27"]);
    expect(details(session)).toMatchObject({
      Requests: "3",
      Duration: "n/a",
      "Peak Context": "n/a",
    });
  });

  it("shows the issue, hours and both parts of a mixed cost", async () => {
    const session = {
      ...(await snapshotSession("cache_expiry")),
      project: "C:\\work\\tool\\",
      issue: "#42",
      duration_ms: 3_900_000,
      measured_usd: 1,
      estimated_usd: 3,
      subagent_usd: 1,
      priced_as: { "model-b-2": "model-b", "model-b-3": "model-b" },
    };
    expect(sessionItem(session)).toMatchObject({
      title: "tool",
      accessories: ["claude-code", "#42", "1h05m", "$1.00 + ~$3.00"],
      keywords: ["C:\\work\\tool\\", "tool", "#42"],
    });
    expect(details(session)).toMatchObject({ "Subagent Share": "25%", "Priced As": "model-b" });
  });

  it("shows a measured cost of 0 without a share", async () => {
    const session = {
      ...(await snapshotSession("cache_expiry")),
      estimated_usd: 0,
    };
    expect(sessionItem(session).accessories.at(-1)).toBe("$0.00");
    expect(details(session)["Subagent Share"]).toBe("n/a");
  });
});

describe("filterBySource", () => {
  it("keeps the rows of the source in the order of the report", async () => {
    const sessions = await snapshotSessions();
    expect(sourcesOf(sessions)).toEqual(["claude-code", "copilot-cli"]);
    const filtered = filterBySource(sessions, "copilot-cli");
    expect(filtered.source).toBe("copilot-cli");
    expect(filtered.sessions.map((session) => session.session)).toEqual(["cp-1"]);
    expect(filterBySource(sessions, "claude-code").sessions[0]?.session).toBe("cache_expiry");
  });

  it("filters nothing for no source and for one the rows do not have", async () => {
    const sessions = await snapshotSessions();
    expect(filterBySource(sessions, null)).toEqual({ source: null, sessions });
    expect(filterBySource(sessions, "opencode")).toEqual({ source: null, sessions });
    expect(filterBySource([], "opencode")).toEqual({ source: null, sessions: [] });
  });
});

describe("sinceArgument", () => {
  it("is the instant of local midnight for today", () => {
    const now = new Date(2026, 9, 4, 15, 30, 12);
    expect(sinceArgument("today", now)).toBe(new Date(2026, 9, 4).toISOString());
  });

  it("is the period itself otherwise", () => {
    expect(sinceArgument("7d", new Date())).toBe("7d");
    expect(sinceArgument("30d", new Date())).toBe("30d");
  });

  it("knows the values of the dropdown only", () => {
    expect(isPeriod("today")).toBe(true);
    expect(isPeriod("toString")).toBe(false);
    expect(isPeriod("")).toBe(false);
  });
});

describe("githubIssueUrl", () => {
  it.each([
    "git@github.com:acme/demo.git",
    "git@github.com:acme/demo",
    "https://github.com/acme/demo.git\n",
    "https://github.com/acme/demo/",
  ])("builds the URL from %j", (remote) => {
    expect(githubIssueUrl(remote, "#7")).toBe("https://github.com/acme/demo/issues/7");
  });

  it.each<[string, string | null]>([
    ["git@gitlab.com:acme/demo.git", "#7"],
    ["https://github.com.example.org/acme/demo", "#7"],
    ["ssh://git@github.com/acme/demo", "#7"],
    ["https://github.com/acme", "#7"],
    ["https://github.com/acme/..", "#7"],
    ["", "#7"],
    ["git@github.com:acme/demo", null],
    ["git@github.com:acme/demo", "7a"],
  ])("offers none for %j and issue %j", (remote, issue) => {
    expect(githubIssueUrl(remote, issue)).toBeUndefined();
  });
});
