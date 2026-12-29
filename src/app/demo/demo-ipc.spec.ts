// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import angular from "../../../angular.json";
import type {
  AdviceReport,
  Answer,
  BudgetReport,
  CallTree,
  CompareReport,
  ContextReport,
  CostData,
  EfficiencyReport,
  FlowData,
  LiveReport,
  SessionSummary,
  SkillsData,
  SourceOverview,
  Timeline,
  TipsReport,
  UnusedReport,
} from "../core/types";
import { FIXED_ZONE } from "./backend";
import { DemoIpc } from "./demo-ipc";

const ipc = new DemoIpc();
const data = async <T>(command: string, args?: Record<string, unknown>) =>
  (await ipc.invoke<Answer<T>>(command, args)).data;

/** What the views call (`analysis()` and `ipc.invoke` outside the export to a file). */
const VIEW_COMMANDS = [
  "refresh",
  "overview",
  "skills",
  "advice",
  "tips",
  "context",
  "unused",
  "flow",
  "cost",
  "budget",
  "efficiency",
  "trend",
  "compare",
  "resources",
  "sessions",
  "cli_tools_status",
  "live",
];

afterEach(() => delete window.__demoFailures);

describe("DemoIpc", () => {
  it("answers every command the views call, the same every time", async () => {
    for (const command of VIEW_COMMANDS) {
      const first = await ipc.invoke<Answer<unknown>>(command, { by: "model", minutes: 15 });
      expect(first.errors, command).toEqual([]);
      expect(await ipc.invoke(command, { by: "model", minutes: 15 }), command).toEqual(first);
    }
    expect(window.__demoFailures).toBeUndefined();
  });

  it("is pinned to UTC, the zone of its data", async () => {
    expect(FIXED_ZONE).toBe("UTC");
    expect(await ipc.invoke("time_zones")).toEqual(["UTC"]);
  });

  it("records a command without an answer and rejects it", async () => {
    await expect(ipc.invoke("export_view")).rejects.toThrow("export_view");
    await expect(ipc.invoke("toString")).rejects.toThrow("toString");
    expect(window.__demoFailures).toEqual(["export_view", "toString"]);
  });

  it("has sessions of Claude Code, OpenCode and Copilot CLI", async () => {
    const found = (await data<SourceOverview[]>("overview")).filter((s) => s.sessions > 0);
    expect(found.map((s) => s.source)).toEqual(["claude-code", "opencode", "copilot-cli"]);
  });

  it("has skill usage, context overhead, unused items and advice", async () => {
    const skills = await data<SkillsData>("skills");
    expect(skills.report.skills.find((s) => s.name === "tdd")!.invocations).toBeGreaterThan(0);
    expect((await data<ContextReport>("context")).rows.length).toBeGreaterThan(0);
    const unused = (await data<UnusedReport>("unused")).items.filter((i) => i.uses === 0);
    expect(unused.map((i) => i.name)).toEqual(["pdf-export", "legacy-deploy", "playwright"]);
    expect((await data<AdviceReport>("advice")).findings.length).toBeGreaterThan(0);
    expect((await data<TipsReport>("tips", { limit: 1 })).tips).toHaveLength(1);
  });

  it("lists the calls by cost, as the analysis does", async () => {
    const { calls } = await data<FlowData>("flow");
    const costs = calls.edges.map((e) => e.usd_measured + e.usd_estimated);
    expect(costs.length).toBeGreaterThan(1);
    expect(costs).toEqual([...costs].sort((a, b) => b - a));
  });

  it("agrees on the requests in the sessions, the cost and the comparison", async () => {
    const sum = (values: number[]) => values.reduce((a, b) => a + b, 0);
    const sessions = await data<SessionSummary[]>("sessions");
    const efficiency = await data<EfficiencyReport>("efficiency", { by: "source" });
    // The sessions list the main agent; the runs of subagents come on top.
    const requests =
      sum(sessions.map((s) => s.requests)) +
      sum(efficiency.subagents.map((s) => s.subagent_requests));
    const cost = await data<CostData>("cost", { by: "project" });
    expect(cost.report.total.requests).toBe(requests);
    expect(sum(cost.report.rows.map((r) => r.requests))).toBe(requests);
    const compare = await data<CompareReport>("compare");
    expect(sum(compare.sources.map((s) => s.requests!))).toBe(requests);
    expect(cost.report.total.measured_usd).toBeGreaterThan(0);
    expect(cost.report.total.estimated_usd).toBeGreaterThan(0);
  });

  it("opens the timeline of a listed session and rejects an unknown one", async () => {
    const sessions = await data<SessionSummary[]>("sessions");
    const compacted = sessions.find((s) => s.id === "3f9a1c2e-checkout-flow")!;
    const t = await data<Timeline>("timeline", { source: compacted.source, id: compacted.id });
    expect(t.points.length).toBeGreaterThan(0);
    expect(t.markers.map((m) => m.kind.type)).toContain("compaction");
    await expect(data("timeline", { source: "claude-code", id: "nope" })).rejects.toThrow(
      "not found",
    );
  });

  it("has live sessions from its history, one with a running subagent", async () => {
    const report = await data<LiveReport>("live", { minutes: 15 });
    const listed = await data<SessionSummary[]>("sessions");
    expect(report.at).toBe("2026-10-01T12:00:00Z");
    expect(report.sessions.map((s) => s.source)).toEqual([
      "copilot-cli",
      "claude-code",
      "opencode",
    ]);
    for (const s of report.sessions) {
      const known = listed.find((l) => l.id === s.id)!;
      expect([s.last_event_at, s.model]).toEqual([known.ended_at, known.model]);
      expect(s.last_event_at >= report.since && s.last_event_at <= report.at).toBe(true);
    }
    const [copilot, claude, opencode] = report.sessions;
    expect(claude.running_subagents).toEqual({ count: 1, measured: false });
    expect(claude.context_share).toBeCloseTo(claude.context_tokens! / 200_000);
    expect(copilot.context_window).toBeNull();
    expect(copilot.context_share).toBeNull();
    expect(opencode.measured_usd).toBeGreaterThan(0);
    expect(opencode.estimated_usd).toBe(0);
    expect((await data<LiveReport>("live", { minutes: 1 })).sessions).toHaveLength(1);
  });

  it("builds the call tree of every listed session from its own figures", async () => {
    let runs = 0;
    for (const s of await data<SessionSummary[]>("sessions")) {
      const tree = await data<CallTree>("call_tree", { source: s.source, id: s.id });
      expect([tree.source, tree.session]).toEqual([s.source, s.id]);
      // The root holds the main agent's requests, the ones of the session list.
      expect(tree.root.requests).toBe(s.requests);
      runs += tree.root.children.filter((c) => c.agent_id !== null).length;
    }
    const { calls } = await data<FlowData>("flow");
    expect(runs).toBe(calls.edges.reduce((sum, e) => sum + e.runs, 0));
    await expect(data("call_tree", { source: "claude-code", id: "nope" })).rejects.toThrow(
      "not found",
    );
  });

  it("lists sessions in the session grouping and applies what-if and without", async () => {
    const cost = await data<CostData>("cost", {
      by: "session",
      whatIf: "claude-haiku",
      without: ["mcp-server:playwright", "skill:gone"],
    });
    expect(cost.report.sessions).toHaveLength(10);
    expect(cost.what_if!.target).toBe("claude-haiku-4-5");
    expect(cost.what_if!.total.what_if_usd).toBeLessThan(cost.what_if!.total.actual_usd);
    expect(cost.without!.rows.map((r) => r.item)).toEqual(["playwright"]);
    expect(cost.without!.warnings).toEqual(["`skill:gone` matched nothing installed"]);
  });

  it("has one budget that holds and one that is exceeded, from the demo sessions", async () => {
    const { budgets } = await data<BudgetReport>("budget");
    expect(budgets.map((b) => [b.name, b.state])).toEqual([
      ["all agents", "ok"],
      ["webshop", "exceeded"],
    ]);
    // The week from Monday 2026-09-28 holds the days of the cost report from then on.
    const { report } = await data<CostData>("cost", { by: "day" });
    const week = report.rows.filter((r) => r.key >= "2026-09-28");
    expect(budgets[0].requests).toBe(week.reduce((n, r) => n + r.requests, 0));
    expect(budgets[0].measured_usd + budgets[0].estimated_usd).toBeCloseTo(
      week.reduce((n, r) => n + r.measured_usd + r.estimated_usd, 0),
      9,
    );
    // Too early in the month for a projection, not in the week.
    expect(budgets[0].projected_usd).toBeGreaterThan(0);
    expect(budgets[1].projected_usd).toBeNull();
  });

  it("lists every day in order for the grouping by day, one without requests as zeros", async () => {
    const { report } = await data<CostData>("cost", { by: "day" });
    const days = report.rows.map((r) => r.key);
    expect([days[0], days.at(-1)]).toEqual([
      expect.stringMatching(/^2026-0\d-\d\d$/),
      "2026-10-01",
    ]);
    expect(days).toEqual([...days].sort());
    expect(days.length).toBe((Date.parse("2026-10-01") - Date.parse(days[0])) / 86_400_000 + 1);
    expect(report.rows.find((r) => r.key === "2026-09-28")).toMatchObject({
      requests: 0,
      measured_usd: 0,
      estimated_usd: 0,
    });
    expect(report.rows.reduce((n, r) => n + r.requests, 0)).toBe(report.total.requests);
    expect(report.total.commits).toBeUndefined();
  });

  it("rejects a what-if model it has no price for, with the message the view knows", async () => {
    await expect(data("cost", { by: "model", whatIf: "nope" })).rejects.toThrow(
      /^no price for the what-if model/,
    );
  });
});

describe("demo build configuration", () => {
  const build = angular.projects.agentlens.architect.build;

  it("is the only one that replaces the backend", () => {
    expect(build.configurations.demo.fileReplacements).toEqual([
      { replace: "src/app/core/backend.ts", with: "src/app/demo/backend.ts" },
    ]);
    expect(build.configurations.production).not.toHaveProperty("fileReplacements");
    expect(build.defaultConfiguration).toBe("production");
  });

  it("is the only way into the demo code", () => {
    const sources = import.meta.glob<string>(["../**/*.ts", "!../demo/**"], {
      query: "?raw",
      import: "default",
      eager: true,
    });
    const importers = Object.entries(sources).filter(([, text]) =>
      /from "[^"]*\/demo\/|import\("[^"]*\/demo\//.test(text),
    );
    expect(Object.keys(sources).length).toBeGreaterThan(10);
    expect(importers.map(([file]) => file)).toEqual([]);
  });
});
