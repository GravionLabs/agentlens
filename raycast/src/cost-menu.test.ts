import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import costSample from "../../src/app/core/samples/cost.json";
import { costMenu, costRuns, type CostSnapshot, type Failure } from "./cost-menu";
import type { CostReport, SessionCost } from "./types";

const SNAPSHOT = new URL(
  "../../crates/agentlens-core/tests/it/snapshots/it__output_contract__cost_by_session.snap",
  import.meta.url,
);
const text = readFileSync(SNAPSHOT, "utf8");
const bySession: CostReport = JSON.parse(text.slice(text.indexOf("\n{"))).data.report;
const sample: CostReport = costSample.data.report;

const NOW = new Date(2026, 11, 28, 15, 0);
const FAILURE: Failure = { title: "AgentLens took too long", message: "Too slow.", stderr: "" };

const session = (source: string, over: Partial<SessionCost> = {}): SessionCost => ({
  ...bySession.sessions![0],
  source,
  measured_usd: 0,
  estimated_usd: 0,
  requests: 1,
  unpriced_requests: 0,
  ...over,
});

/** A report with the given amounts in its total. */
const report = (total: Partial<CostReport["total"]>, sessions?: SessionCost[]): CostReport => ({
  rows: [],
  total: { ...sample.total, premium_requests: 0, unpriced_requests: 0, ...total },
  sessions,
});

const snapshot = (over: Partial<CostSnapshot> = {}): CostSnapshot => ({
  today: report({ measured_usd: 4.2, estimated_usd: 0 }),
  week: report({ measured_usd: 10, estimated_usd: 2.5 }),
  month: report({ measured_usd: 0, estimated_usd: 0, requests: 0 }),
  updatedAt: new Date(2026, 11, 28, 9, 5).getTime(),
  ...over,
});

describe("costMenu", () => {
  it("shows today's cost as the title and the three periods", () => {
    expect(costMenu(snapshot(), undefined, NOW)).toEqual({
      title: "$4.20",
      lines: ["Today: $4.20", "Last 7 days: ~$12.50", "Last 30 days: n/a"],
      updated: "Updated 09:05",
    });
  });

  it("shows the sample and the sessions of the snapshot", () => {
    const menu = costMenu(snapshot({ today: bySession, week: sample }), undefined, NOW);
    expect(menu.title).toBe("~$0.27");
    expect(menu.lines).toContain("Last 7 days: ~$0.01");
    expect(menu.lines).toContain("    Claude Code: ~$0.27");
    expect(menu.lines).toContain("    Copilot CLI: n/a");
  });

  it("sums the sessions of each source and names the sources", () => {
    const sessions = [
      session("claude-code", { measured_usd: 1 }),
      session("opencode", { estimated_usd: 0.5 }),
      session("claude-code", { estimated_usd: 0.25 }),
      session("copilot-cli", { unpriced_requests: 1 }),
      session("vscode-copilot", { measured_usd: 3 }),
      session("new-client", { measured_usd: 2 }),
    ];
    const today = report({ measured_usd: 6, estimated_usd: 0.75 }, sessions);
    expect(costMenu(snapshot({ today }), undefined, NOW).lines.slice(1, -2)).toEqual([
      "    Claude Code: ~$1.25",
      "    OpenCode: ~$0.50",
      "    Copilot CLI: n/a",
      "    VS Code Copilot: $3.00",
      "    new-client: $2.00",
    ]);
  });

  it("shows premium requests as their own line, not as money", () => {
    const today = report({ measured_usd: 1, estimated_usd: 0, premium_requests: 2.5 });
    const menu = costMenu(snapshot({ today }), undefined, NOW);
    expect(menu.lines[1]).toBe("Copilot premium requests today: 2.5");
    expect(menu.title).toBe("$1.00");
  });

  it("shows n/a for a day without sessions", () => {
    const today = report({ measured_usd: 0, estimated_usd: 0, requests: 0 });
    const menu = costMenu(snapshot({ today }), undefined, NOW);
    expect(menu.title).toBe("n/a");
    expect(menu.lines[0]).toBe("Today: n/a");
    expect(menu.lines).toHaveLength(3);
  });

  it("keeps the last value and marks it as stale when a refresh failed", () => {
    const menu = costMenu(snapshot(), FAILURE, NOW);
    expect(menu.title).toBe("$4.20*");
    expect(menu.stale).toBe("Stale: last updated 09:05 (Too slow.)");
    expect(menu.lines[0]).toBe("Today: $4.20");
    expect(menu.error).toBeUndefined();
  });

  it("adds the date to the time of a refresh of an earlier day", () => {
    const updatedAt = new Date(2026, 11, 27, 23, 50).getTime();
    const menu = costMenu(snapshot({ updatedAt }), FAILURE, NOW);
    expect(menu.stale).toBe("Stale: last updated 2026-12-27 23:50 (Too slow.)");
  });

  it("shows the error when there is no earlier value", () => {
    expect(costMenu(undefined, FAILURE, NOW)).toEqual({ title: "n/a", lines: [], error: FAILURE });
  });

  it("shows no amount before the first refresh ends", () => {
    expect(costMenu(undefined, undefined, NOW)).toEqual({ title: "…", lines: [] });
  });
});

describe("costRuns", () => {
  it("asks for today since local midnight and for 7 and 30 days", () => {
    const midnight = new Date(2026, 11, 28).toISOString();
    expect(costRuns(NOW)).toEqual([
      ["cost", "--by", "session", "--since", midnight],
      ["cost", "--since", "7d"],
      ["cost", "--since", "30d"],
    ]);
  });
});
