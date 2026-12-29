// The demo reports about sessions, tokens and money, all derived from `data.ts`.
import type {
  BudgetReport,
  BudgetUse,
  CliTools,
  CallEdge,
  CallNode,
  CallTree,
  CompareReport,
  CostData,
  CostRow,
  EfficiencyReport,
  FlowData,
  LiveReport,
  LiveSession,
  ResourceReport,
  ResourceRow,
  RoleRow,
  SessionCost,
  SourceId,
  SourceOverview,
  Timeline,
  TrendReport,
  WithoutReport,
} from "../core/types";
import {
  DEMO_NOW,
  type DemoSession,
  HAIKU,
  HOME,
  MCP_SERVERS,
  NO_USAGE,
  PRICES,
  SECONDS_PER_REQUEST,
  SESSIONS,
  SKILLS,
  SONNET,
  type Usage,
  addUsage,
  agentUsage,
  cost,
  summary,
} from "./data";

const SOURCES: SourceId[] = ["claude-code", "opencode", "copilot-cli", "vscode-copilot"];

const ROOTS: Partial<Record<SourceId, string>> = {
  "claude-code": `${HOME}/.claude/projects`,
  opencode: `${HOME}/.local/share/opencode`,
  "copilot-cli": `${HOME}/.copilot/session-state`,
};

const of = (source: SourceId) => SESSIONS.filter((s) => s.source === source);
const sum = <T>(items: readonly T[], value: (item: T) => number) =>
  items.reduce((total, item) => total + value(item), 0);
export const usageOf = (sessions: readonly DemoSession[]): Usage =>
  sessions.reduce((total, s) => addUsage(total, s.usage), NO_USAGE);
const contextOf = (u: Usage) => u.input + u.cache_read + u.cache_write;
const hitRate = (u: Usage) => (contextOf(u) > 0 ? u.cache_read / contextOf(u) : null);
const durationMs = (s: DemoSession) => Date.parse(s.endedAt) - Date.parse(s.startedAt);

export function overview(): SourceOverview[] {
  return SOURCES.map((source) => {
    const sessions = of(source);
    const root = ROOTS[source];
    return {
      source,
      found: root !== undefined,
      roots: root ? [root] : [],
      note: root ? null : "no VS Code user directory with chat storage found",
      sessions: sessions.length,
      events: sum(sessions, (s) => s.usage.requests * 4),
      warnings: 0,
      errors: [],
    };
  });
}

export function sessions() {
  return SESSIONS.map(summary);
}

export function timeline(source: unknown, id: unknown): Timeline {
  const s = SESSIONS.find((x) => x.source === source && x.id === id);
  if (!s) throw new Error(`session ${String(id)} not found`);
  return { session: summary(s), points: s.points, markers: s.markers, thinned_from: null };
}

/** The call tree of a demo session, from its markers and runs. The main agent called every run. */
export function callTree(source: unknown, id: unknown): CallTree {
  const s = SESSIONS.find((x) => x.source === source && x.id === id);
  if (!s) throw new Error(`session ${String(id)} not found`);
  const node = (kind: CallNode["kind"], at: string | null, values: Partial<CallNode> = {}) => ({
    agent_id: null,
    kind,
    role: "",
    agent_type: null,
    depth: null,
    model: null,
    started_at: at,
    duration_ms: null,
    linked: true,
    ...NO_USAGE,
    measured: true,
    usd_measured: 0,
    usd_estimated: 0,
    unpriced_requests: 0,
    children: [],
    ...values,
  });
  const own = (usage: Usage, usd: number): Partial<CallNode> => ({
    ...usage,
    model: s.model,
    usd_measured: s.costMeasured ? usd : 0,
    usd_estimated: s.costMeasured ? 0 : usd,
  });
  const tool = (name: string, at: string | null, count: number, failed = 0): CallNode =>
    node("tool-calls", at, { name, count, failed, duration_ms: count * 1500 });

  let run = 0;
  const children = s.markers.flatMap((m): CallNode[] => {
    switch (m.kind.type) {
      case "skill":
        return [
          node("skill-load", m.at, {
            name: m.kind.name,
            count: 1,
            trigger: m.kind.trigger,
            tokens_estimated: 1200,
          }),
        ];
      case "compaction":
        return [node("compaction", m.at)];
      case "tool-error":
        return [tool(m.kind.tool, m.at, 3, 1)];
      case "agent-call": {
        const spec = s.agents![run];
        const usage = agentUsage(spec);
        return [
          node(spec.kind, m.at, {
            ...own(usage, cost(s.model, usage)),
            agent_id: `${s.id}-run-${++run}`,
            role: spec.role,
            agent_type: spec.kind === "agent" ? spec.role : "general-purpose",
            depth: 1,
            duration_ms: m.kind.duration_ms,
            children: [tool("Read", m.at, spec.requests - 1)],
          }),
        ];
      }
      default:
        return [];
    }
  });
  return {
    source: s.source,
    session: s.id,
    thinned_from: null,
    root: node("main", s.startedAt, {
      ...own(s.main, s.usd - s.subagentUsd),
      role: "main",
      duration_ms: null,
      children,
    }),
  };
}

export function flow(): FlowData {
  const runs = SESSIONS.flatMap((s) => (s.agents ?? []).map((run) => ({ s, run })));
  const roles = [...new Set(runs.map((r) => r.run.role))];
  return {
    growth: {
      sessions: SESSIONS.map((s) => {
        const window = s.model.startsWith("claude") ? 200_000 : 272_000;
        return {
          source: s.source,
          session: s.id,
          project: s.project,
          model: s.model,
          requests: s.requests,
          first_tokens: s.first,
          last_tokens: s.points[s.points.length - 1].context_tokens,
          peak_tokens: s.peakTokens,
          compactions: s.compactAt === undefined ? [] : [s.peak],
          window,
          window_basis: "documented" as const,
          near_limit: s.peakTokens > window * 0.9,
          files_written: s.filesWritten,
          files_read: s.filesRead,
          files_measured: s.source !== "copilot-cli",
          ended_in_period: true,
        };
      }),
    },
    errors: {
      tools: [
        { source: "claude-code", tool: "Bash", calls: 214, errors: 19, unknown: 0, loops: 2 },
        { source: "claude-code", tool: "Edit", calls: 131, errors: 6, unknown: 0, loops: 0 },
        { source: "opencode", tool: "bash", calls: 77, errors: 5, unknown: 0, loops: 1 },
        { source: "copilot-cli", tool: "view", calls: 58, errors: 1, unknown: 2, loops: 0 },
      ],
      loops: [
        {
          source: "claude-code",
          session: "8e52b0aa-db-migration",
          tool: "Bash",
          input: "cargo test ledger::migrate",
          calls: 5,
          errors: 5,
        },
      ],
    },
    hooks: {
      hooks: [
        {
          source: "claude-code",
          hook: "PostToolUse",
          runs: 131,
          failures: 3,
          unknown: 0,
          total_ms: 41_800,
        },
        {
          source: "copilot-cli",
          hook: "preToolUse",
          runs: 58,
          failures: 0,
          unknown: 0,
          total_ms: 6400,
        },
      ],
      permissions: [{ source: "copilot-cli", prompts: 14, answered: 13, total_wait_ms: 96_000 }],
      unavailable: { opencode: of("opencode").length },
    },
    calls: {
      nodes: [
        { role: "main", kind: "main", runs: 0 },
        ...roles.map((role) => {
          const own = runs.filter((r) => r.run.role === role);
          return { role, kind: own[0].run.kind, runs: own.length };
        }),
      ],
      // By cost, then runs: the order of the analysis.
      edges: roles
        .map((role): CallEdge => {
          const own = runs.filter((r) => r.run.role === role);
          const u = own.reduce((t, r) => addUsage(t, agentUsage(r.run)), NO_USAGE);
          return {
            from: "main",
            to: role,
            linked: true,
            runs: own.length,
            sessions: new Set(own.map((r) => r.s.id)).size,
            ...u,
            measured: true,
            usd_measured: sum(own, (r) =>
              r.s.costMeasured ? cost(r.s.model, agentUsage(r.run)) : 0,
            ),
            usd_estimated: sum(own, (r) =>
              r.s.costMeasured ? 0 : cost(r.s.model, agentUsage(r.run)),
            ),
            unpriced_requests: 0,
          };
        })
        .sort(
          (a, b) =>
            b.usd_measured + b.usd_estimated - (a.usd_measured + a.usd_estimated) ||
            b.runs - a.runs,
        ),
    },
  };
}

function costRow(key: string, rows: readonly DemoSession[], outcome: boolean): CostRow {
  const u = usageOf(rows);
  const measured_usd = sum(rows, (s) => (s.costMeasured ? s.usd : 0));
  const estimated_usd = sum(rows, (s) => (s.costMeasured ? 0 : s.usd));
  const row: CostRow = {
    key,
    ...u,
    measured_usd,
    estimated_usd,
    unpriced_requests: 0,
    premium_requests: sum(rows, (s) => (s.source === "copilot-cli" ? s.requests : 0)),
    ai_credits: 0,
  };
  if (!outcome) return row;
  // Copilot CLI records no commits: n/a, never 0.
  const recorded = rows.filter((s) => s.source !== "copilot-cli");
  const commits = recorded.length > 0 ? sum(recorded, (s) => s.commits) : null;
  const pull_requests = recorded.length > 0 ? sum(recorded, (s) => s.pullRequests) : null;
  const usd = sum(recorded, (s) => s.usd);
  return {
    ...row,
    commits,
    pull_requests,
    outcome_measured: recorded.length > 0 ? true : null,
    outcome_partial: recorded.length > 0 && recorded.length < rows.length,
    usd_per_commit: commits ? usd / commits : null,
    usd_per_pull_request: pull_requests ? usd / pull_requests : null,
    outcome_cost_estimated: recorded.some((s) => !s.costMeasured),
  };
}

function sessionCost(s: DemoSession): SessionCost {
  const commits = s.source === "copilot-cli" ? null : s.commits;
  const pull_requests = s.source === "copilot-cli" ? null : s.pullRequests;
  return {
    source: s.source,
    session: s.id,
    project: s.project,
    started_at: s.startedAt,
    duration_ms: durationMs(s),
    issue: s.issue,
    issue_source: s.issue ? "branch" : null,
    models: [s.model],
    requests: s.usage.requests,
    main_requests: s.main.requests,
    peak_context: s.peakTokens,
    input: s.usage.input,
    cache_read: s.usage.cache_read,
    cache_write: s.usage.cache_write,
    output: s.usage.output,
    measured_usd: s.costMeasured ? s.usd : 0,
    estimated_usd: s.costMeasured ? 0 : s.usd,
    unpriced_requests: 0,
    subagent_usd: s.subagentUsd,
    ai_credits: 0,
    commits,
    pull_requests,
    outcome_measured: commits !== null,
    usd_per_commit: commits ? s.usd / commits : null,
    usd_per_pull_request: pull_requests ? s.usd / pull_requests : null,
    outcome_cost_estimated: !s.costMeasured,
    ended_in_period: true,
  };
}

/** Tokens a "without" item adds to each request, by `kind:name` as the views send it. */
function itemTokens(kind: string, name: string): number | null {
  if (kind === "skill") return SKILLS.find((s) => s.name === name)?.listing ?? null;
  if (kind === "mcp-server") {
    const server = MCP_SERVERS.find((s) => s.name === name);
    return server ? server.definitionTokens + server.instructionTokens : null;
  }
  return null;
}

function withoutReport(items: string[]): WithoutReport {
  const requests = sum(SESSIONS, (s) => s.usage.requests);
  const rows: WithoutReport["rows"] = [];
  const warnings: string[] = [];
  for (const item of items) {
    const [kind, ...rest] = item.split(":");
    const name = rest.join(":");
    const each = itemTokens(kind, name);
    if (each === null) {
      warnings.push(`\`${item}\` matched nothing installed`);
      continue;
    }
    rows.push({
      item: name,
      kind: kind as "skill" | "mcp-server",
      installations: 1,
      requests,
      tokens: { count: each * requests, measured: false },
      cost_usd: (each * requests * PRICES[SONNET].cacheRead) / 1e6,
      unpriced_requests: 0,
      detail: `1 installation, ${requests} requests`,
    });
  }
  return {
    rows,
    total: {
      requests: rows.length > 0 ? requests : 0,
      tokens: { count: sum(rows, (r) => r.tokens.count), measured: false },
      cost_usd: sum(rows, (r) => r.cost_usd),
      unpriced_requests: 0,
    },
    notes: ["Estimated: the tokens come from the sizes of the listings, not from the client."],
    warnings,
  };
}

function whatIf(target: string): CostData["what_if"] {
  const model = Object.keys(PRICES).find((m) => m.startsWith(target));
  if (!model) throw new Error(`no price for the what-if model "${target}"`);
  const rows = [...new Set(SESSIONS.map((s) => s.model))].map((name) => {
    const u = usageOf(SESSIONS.filter((s) => s.model === name));
    return {
      model: name,
      requests: u.requests,
      actual_usd: cost(name, u),
      what_if_usd: cost(model, u),
      excluded_requests: 0,
    };
  });
  return {
    target: model,
    rows,
    total: {
      model: "total",
      requests: sum(rows, (r) => r.requests),
      actual_usd: sum(rows, (r) => r.actual_usd),
      what_if_usd: sum(rows, (r) => r.what_if_usd),
      excluded_requests: 0,
    },
  };
}

const COST_KEYS: Record<string, (s: DemoSession) => string> = {
  model: (s) => s.model,
  project: (s) => s.project,
  branch: (s) => s.branch,
  issue: (s) => s.issue ?? "(no issue)",
  session: (s) => s.id,
  day: (s) => s.startedAt.slice(0, 10),
};

function grouped(key: (s: DemoSession) => string): [string, DemoSession[]][] {
  const groups = new Map<string, DemoSession[]>();
  for (const s of SESSIONS) {
    const name = key(s);
    groups.set(name, [...(groups.get(name) ?? []), s]);
  }
  return [...groups];
}

/** Every day from the first one with a session to the demo's "now", also one without a session. */
function demoDays(): string[] {
  const first = Math.min(...SESSIONS.map((s) => Date.parse(s.startedAt.slice(0, 10))));
  const days: string[] = [];
  for (let at = first; at <= Date.parse(DEMO_NOW); at += 86_400_000) {
    days.push(new Date(at).toISOString().slice(0, 10));
  }
  return days;
}

/** The day rows as the core lists them: oldest first, a row of zeros for a day without requests. */
function dayRows(): CostRow[] {
  const groups = new Map(grouped(COST_KEYS["day"]));
  return demoDays().map((day) => costRow(day, groups.get(day) ?? [], false));
}

/** The budgets the demo's `budgets.json` would have: their windows hold the demo's "now". */
const BUDGETS = [
  {
    name: "all agents",
    per: "week",
    amount_usd: 40,
    project: null,
    since: "2026-09-28T00:00:00Z",
    until: "2026-10-05T00:00:00Z",
  },
  {
    name: "webshop",
    per: "month",
    amount_usd: 2,
    project: `${HOME}/projects/webshop`,
    since: "2026-10-01T00:00:00Z",
    until: "2026-11-01T00:00:00Z",
  },
] as const;

const WARN_AT_PERCENT = 80;

export function budgetData(): BudgetReport {
  const now = Date.parse(DEMO_NOW);
  return {
    budgets: BUDGETS.map((b): BudgetUse => {
      const own = SESSIONS.filter(
        (s) =>
          Date.parse(s.startedAt) >= Date.parse(b.since) &&
          (b.project === null || s.project === b.project),
      );
      const row = costRow(b.name, own, false);
      const used = row.measured_usd + row.estimated_usd;
      const percent = (used * 100) / b.amount_usd;
      const elapsed = (now - Date.parse(b.since)) / (Date.parse(b.until) - Date.parse(b.since));
      return {
        ...b,
        source: null,
        warn_at_percent: WARN_AT_PERCENT,
        requests: row.requests,
        measured_usd: row.measured_usd,
        estimated_usd: row.estimated_usd,
        used_percent: percent,
        // As the core: no projection before 5 % of the window have passed.
        projected_usd: elapsed >= 0.05 ? used / elapsed : null,
        state: percent >= 100 ? "exceeded" : percent >= WARN_AT_PERCENT ? "warning" : "ok",
        unpriced_requests: 0,
        unpriced_models: {},
        premium_requests: row.premium_requests,
        ai_credits: row.ai_credits,
      };
    }),
  };
}

export function costData(by: unknown, target: unknown, without: unknown): CostData {
  const group = typeof by === "string" && by in COST_KEYS ? by : "model";
  const outcome = group !== "model" && group !== "day";
  const rows =
    group === "day"
      ? dayRows()
      : grouped(COST_KEYS[group])
          .map(([name, own]) => {
            const row = costRow(name, own, outcome);
            return group === "issue" && own[0].issue
              ? { ...row, issue_source: "branch" as const }
              : row;
          })
          .sort((a, b) => b.measured_usd + b.estimated_usd - a.measured_usd - a.estimated_usd);
  const items = Array.isArray(without) ? (without as string[]) : [];
  return {
    report: {
      rows,
      total: costRow("total", SESSIONS, outcome),
      unpriced_models: {},
      ...(group === "session" ? { sessions: SESSIONS.map(sessionCost) } : {}),
    },
    what_if: typeof target === "string" && target ? whatIf(target) : null,
    without: items.length > 0 ? withoutReport(items) : null,
  };
}

function roleRow(
  role: string,
  kind: RoleRow["kind"],
  runs: number,
  u: Usage,
  usd: number,
  models: string[],
  firstContext: number,
): RoleRow {
  return {
    role,
    kind,
    runs,
    requests: u.requests,
    requests_per_run: u.requests / runs,
    input: u.input,
    cache_read: u.cache_read,
    cache_write: u.cache_write,
    output: u.output,
    usd,
    usd_per_run: usd / runs,
    cost_measured: false,
    unpriced_requests: 0,
    models,
    first_request_context: { count: firstContext, measured: true },
    uncached_after_first: { count: u.input, measured: true },
    hit_rate: hitRate(u),
  };
}

const MIB = 1024 ** 2;

/** Poimen samples for the Claude Code sessions only; the other clients ran outside of it. */
export function resources(by: unknown): ResourceReport {
  const key: (s: DemoSession) => string =
    by === "project"
      ? (s) => s.project
      : by === "branch"
        ? (s) => s.branch
        : by === "issue"
          ? (s) => (s.issue ? `#${s.issue}` : "(unassigned)")
          : (s) => s.id;
  const sampled = (s: DemoSession) => s.source === "claude-code";
  const peak = (s: DemoSession) => Math.round(s.peakTokens / 200) * MIB;
  const rows: ResourceRow[] = grouped(key).map(([name, own]) => {
    const data = own.filter(sampled);
    const row = { key: name, sessions: own.length, sessions_with_data: data.length };
    if (data.length === 0) return { ...row, peak_memory: null, cpu_time: null, samples: null };
    return {
      ...row,
      peak_memory: { bytes: Math.max(...data.map(peak)), kind: "pss", measured: true },
      cpu_time: { millis: sum(data, (s) => s.requests * 1500), measured: false },
      samples: {
        count: sum(data, (s) => Math.ceil(durationMs(s) / 10_000)),
        from: data.map((s) => s.startedAt).sort()[0],
        to: data.map((s) => s.endedAt).sort()[data.length - 1],
        measured: true,
      },
    };
  });
  rows.sort((a, b) => (b.peak_memory?.bytes ?? -1) - (a.peak_memory?.bytes ?? -1));
  const withData = SESSIONS.filter(sampled).length;
  return {
    rows,
    commands: ["cargo", "node", "rg"].map((command, i) => ({
      command,
      peak_memory: { bytes: (900 >> i) * MIB, kind: "pss", measured: true },
      cpu_time: { millis: 240_000 >> i, measured: false },
      sessions: withData - i,
    })),
    sessions: SESSIONS.length,
    sessions_with_data: withData,
    sessions_without_data: SESSIONS.length - withData,
    notes: ["A peak is the largest sampled value; the real peak can lie between two samples."],
  };
}

export function efficiency(by: unknown): EfficiencyReport {
  const key: (s: DemoSession) => string =
    by === "project" ? (s) => s.project : by === "session" ? (s) => s.id : (s) => s.source;
  const cache = grouped(key).map(([name, own]) => {
    const u = usageOf(own);
    return {
      key: name,
      source: own[0].source,
      requests: u.requests,
      input: u.input,
      cache_read: u.cache_read,
      cache_write: u.cache_write,
      hit_rate: hitRate(u),
    };
  });
  const subagents = SOURCES.filter((source) => of(source).length > 0).map((source) => {
    const own = of(source);
    const u = usageOf(own);
    const sub = own
      .flatMap((s) => s.agents ?? [])
      .reduce((t, run) => addUsage(t, agentUsage(run)), NO_USAGE);
    return {
      source,
      requests: u.requests,
      subagent_requests: sub.requests,
      tokens: contextOf(u) + u.output,
      subagent_tokens: contextOf(sub) + sub.output,
      usd: sum(own, (s) => s.usd),
      subagent_usd: sum(own, (s) => s.subagentUsd),
      unpriced_requests: 0,
    };
  });
  const mainUsage = SESSIONS.reduce((t, s) => addUsage(t, s.main), NO_USAGE);
  const runs = SESSIONS.flatMap((s) => (s.agents ?? []).map((run) => ({ s, run })));
  const roles: RoleRow[] = [
    roleRow(
      "main",
      "main",
      SESSIONS.length,
      mainUsage,
      sum(SESSIONS, (s) => s.usd - s.subagentUsd),
      [...new Set(SESSIONS.map((s) => s.model))],
      Math.round(sum(SESSIONS, (s) => s.first) / SESSIONS.length),
    ),
    ...[...new Set(runs.map((r) => r.run.role))].map((role) => {
      const own = runs.filter((r) => r.run.role === role);
      return roleRow(
        role,
        own[0].run.kind === "agent" ? "agent-type" : "skill",
        own.length,
        own.reduce((t, r) => addUsage(t, agentUsage(r.run)), NO_USAGE),
        sum(own, (r) => cost(r.s.model, agentUsage(r.run))),
        [...new Set(own.map((r) => r.s.model))],
        own[0].run.context,
      );
    }),
  ];
  return { cache, subagents, roles };
}

export function compare(): CompareReport {
  const errors: Partial<Record<SourceId, [number, number]>> = {
    "claude-code": [345, 25],
    opencode: [77, 5],
    "copilot-cli": [58, 1],
  };
  return {
    sources: SOURCES.filter((source) => of(source).length > 0).map((source) => {
      const own = of(source);
      const u = usageOf(own);
      const [calls, failed] = errors[source]!;
      const loads = own.flatMap((s) => s.skills);
      const overhead = sum(
        loads,
        ([name]) => SKILLS.find((skill) => skill.name === name)?.load ?? 0,
      );
      const total = sum(own, durationMs);
      return {
        source,
        sessions: own.length,
        requests: u.requests,
        input_tokens: contextOf(u),
        output_tokens: u.output,
        cache_hit_rate: hitRate(u),
        tool_calls: calls,
        tool_errors: failed,
        tool_error_rate: failed / calls,
        skill_invocations: loads.length,
        skill_overhead_tokens: { count: overhead, measured: false },
        total_duration_ms: total,
        mean_session_ms: Math.round(total / own.length),
      };
    }),
  };
}

/** A figure against a previous period that was `factor` times as large. */
export function delta(after: number, factor: number, measured = true) {
  const before = after * factor;
  return {
    before,
    after,
    change: after - before,
    change_pct: before === 0 ? null : ((after - before) / before) * 100,
    measured,
  };
}

export function trend(): TrendReport {
  const u = usageOf(SESSIONS);
  const day = 24 * 3_600_000;
  const now = Date.parse(DEMO_NOW);
  const window = (from: number, to: number, count: number) => ({
    since: new Date(now - from * day).toISOString(),
    until: new Date(now - to * day).toISOString(),
    sessions: count,
  });
  const subagentRequests = sum(SESSIONS, (s) => s.usage.requests - s.main.requests);
  return {
    windows: {
      current: window(30, 0, SESSIONS.length),
      against: window(60, 30, 8),
      normalized: false,
    },
    volume: {
      sessions: delta(SESSIONS.length, 0.8),
      requests: delta(u.requests, 0.84),
      subagent_requests: delta(subagentRequests, 0.6),
      tokens: delta(contextOf(u) + u.output, 0.9),
      context_tokens: delta(contextOf(u), 0.91),
      large_context_requests: delta(
        sum(SESSIONS, (s) => s.points.filter((p) => p.context_tokens >= 200_000).length),
        2,
      ),
    },
    cost: {
      measured_usd: delta(
        sum(SESSIONS, (s) => (s.costMeasured ? s.usd : 0)),
        0.93,
      ),
      estimated_usd: delta(
        sum(SESSIONS, (s) => (s.costMeasured ? 0 : s.usd)),
        1.12,
        false,
      ),
      unpriced_requests: delta(0, 1),
    },
    efficiency: {
      cache_hit_rate: delta(hitRate(u)!, 0.95),
      subagent_share: delta(subagentRequests / u.requests, 0.75),
    },
    errors: {
      tool_calls: delta(480, 0.88),
      failed_calls: delta(31, 1.3),
      retry_loops: delta(3, 1.67),
    },
    skills: [
      {
        name: "tdd",
        status: "both",
        loads: delta(5, 0.6),
        overhead_tokens: delta(9000, 0.6, false),
      },
      {
        name: "code-review",
        status: "both",
        loads: delta(5, 0.8),
        overhead_tokens: delta(12_000, 0.8, false),
      },
      {
        name: "db-migration",
        status: "new",
        loads: delta(1, 0),
        overhead_tokens: delta(9800, 0, false),
      },
    ],
  };
}

/** Never offered: a browser has no binaries to link. */
/** The context windows the demo knows; that of GPT is left unknown, as a client without one. */
const WINDOWS: Record<string, number> = { [SONNET]: 200_000, [HAIKU]: 200_000 };

/** Seconds a run counts as running after its last activity, as in the core. */
const RUN_ACTIVITY_MS = 120_000;

/** The sessions of the history with activity in the `minutes` before `DEMO_NOW`, as `api::live`. */
export function live(minutes: unknown): LiveReport {
  const now = Date.parse(DEMO_NOW);
  const since = now - (typeof minutes === "number" ? minutes : 15) * 60_000;
  const rows = SESSIONS.filter((s) => Date.parse(s.endedAt) >= since)
    .sort((a, b) => b.endedAt.localeCompare(a.endedAt))
    .map((s): LiveSession => {
      const tokens = s.points[s.points.length - 1].context_tokens;
      const window = WINDOWS[s.model] ?? null;
      const running = (s.agents ?? []).filter((run) => {
        if (run.at === undefined) return false;
        const end = Date.parse(s.points[run.at].at!) + run.requests * SECONDS_PER_REQUEST * 1000;
        return now - end <= RUN_ACTIVITY_MS;
      }).length;
      return {
        source: s.source,
        id: s.id,
        project: s.project,
        worktree: null,
        branch: s.branch,
        model: s.model,
        started_at: s.startedAt,
        last_event_at: s.endedAt,
        requests: s.usage.requests,
        input: s.usage.input,
        output: s.usage.output,
        cache_read: s.usage.cache_read,
        cache_write: s.usage.cache_write,
        measured_usd: s.costMeasured ? s.usd : 0,
        estimated_usd: s.costMeasured ? 0 : s.usd,
        unpriced_requests: 0,
        ai_credits: 0,
        context_tokens: tokens,
        context_window: window,
        context_share: window === null ? null : tokens / window,
        running_subagents: { count: running, measured: s.source === "copilot-cli" },
      };
    });
  return { at: DEMO_NOW, since: new Date(since).toISOString(), sessions: rows };
}

export function cliTools(): CliTools {
  return {
    supported: true,
    offered: false,
    method: "symlink",
    dir: `${HOME}/.local/bin`,
    created_dir: false,
    on_path: false,
    profile_lines: [],
    tools: [],
    foreign: [],
    note: null,
    error: null,
  };
}
