// The demo reports about skills, MCP servers and context overhead, derived from `data.ts`.
import type {
  AdviceReport,
  ContextReport,
  ContextRow,
  Finding,
  SkillStats,
  SkillsData,
  SourceId,
  TipsReport,
  Tokens,
  UnusedReport,
} from "../core/types";
import {
  type DemoSession,
  HOME,
  LISTING_TOKENS,
  MCP_SERVERS,
  NO_USAGE,
  PRICES,
  SESSIONS,
  SKILLS,
  SONNET,
  type SkillSpec,
  addUsage,
  requestUsage,
} from "./data";
import { usageOf } from "./usage-reports";

const CLIENTS: SourceId[] = ["claude-code", "opencode", "copilot-cli"];

const estimate = (count: number): Tokens => ({ count, measured: false });
const measured = (count: number): Tokens => ({ count, measured: true });
const sum = <T>(items: readonly T[], value: (item: T) => number) =>
  items.reduce((total, item) => total + value(item), 0);
const requests = () => sum(SESSIONS, (s) => s.usage.requests);
/** What `tokens` in each of `count` requests cost when read from the cache. */
const cachedUsd = (tokens: number) => (tokens * PRICES[SONNET].cacheRead) / 1e6;

function loadsOf(skill: SkillSpec) {
  return SESSIONS.flatMap((session) =>
    session.skills
      .filter(([name]) => name === skill.name)
      .map(([, at, trigger]) => ({ session, at, trigger })),
  );
}

function usageFrom(session: DemoSession, from: number) {
  return session.points
    .slice(from)
    .reduce(
      (total, p) => addUsage(total, requestUsage(p.context_tokens, p.output_tokens)),
      NO_USAGE,
    );
}

function skillStats(skill: SkillSpec): SkillStats {
  const loads = loadsOf(skill);
  const carried = sum(loads, (l) => l.session.requests - l.at);
  const days = loads.map((l) => l.session.startedAt.slice(0, 10)).sort();
  const sources = loads.map((l) => l.session.source);
  const after = loads.reduce((t, l) => addUsage(t, usageFrom(l.session, l.at)), NO_USAGE);
  const times = loads.map((l) => l.session.points[l.at].at!).sort();
  const count = (values: string[]) =>
    values.reduce<Record<string, number>>((all, v) => ({ ...all, [v]: (all[v] ?? 0) + 1 }), {});
  return {
    name: skill.name,
    in_inventory: true,
    clients: CLIENTS,
    invocations: loads.length,
    file_uses: 0,
    sessions: new Set(loads.map((l) => l.session.id)).size,
    projects: [...new Set(loads.map((l) => l.session.project))],
    first_used: times[0] ?? null,
    last_used: times[times.length - 1] ?? null,
    triggers: {
      model: loads.filter((l) => l.trigger === "model").length,
      user: loads.filter((l) => l.trigger === "user").length,
      nested: loads.filter((l) => l.trigger === "nested").length,
    },
    by_source: count(sources),
    uses_by_day: count(days),
    load: estimate(skill.load * loads.length),
    unknown_loads: 0,
    carry: {
      requests: carried,
      tokens: estimate(skill.load * carried),
      cache_read_tokens: Math.round(skill.load * carried * 0.91),
      uncached_tokens: Math.round(skill.load * carried * 0.09),
    },
    follow_on: after,
    attributed: after,
    baseline: { requests: requests(), tokens: estimate(skill.listing * requests()) },
    quality: {
      repeat_loads: 0,
      misfires: skill.name === "db-migration" ? 1 : 0,
      compactions_soon: skill.name === "db-migration" ? 1 : 0,
      follow_on_calls: loads.length * 18,
      follow_on_errors: loads.length,
      baseline_calls: 480,
      baseline_errors: 31,
      follow_on_retry_loops: skill.name === "db-migration" ? 1 : 0,
    },
  };
}

export function skills(): SkillsData {
  const u = usageOf(SESSIONS);
  const context = u.input + u.cache_read + u.cache_write;
  const bySource = SESSIONS.reduce<Partial<Record<SourceId, number>>>(
    (all, s) => ({ ...all, [s.source]: (all[s.source] ?? 0) + s.usage.requests }),
    {},
  );
  return {
    report: {
      totals: {
        requests: u.requests,
        subagent_requests: sum(SESSIONS, (s) => s.usage.requests - s.main.requests),
        tokens: context + u.output,
        context_tokens: context,
        large_context_requests: sum(
          SESSIONS,
          (s) => s.points.filter((p) => p.context_tokens >= 200_000).length,
        ),
        measured: true,
        largest_sessions: SESSIONS.map((s) => ({
          id: s.id,
          project: s.project,
          requests: s.requests,
          average_context: Math.round(sum(s.points, (p) => p.context_tokens) / s.requests),
        }))
          .sort((a, b) => b.average_context - a.average_context)
          .slice(0, 5),
        listing_sessions: SESSIONS.filter((s) => s.source === "claude-code").length,
        listing_tokens: estimate(
          LISTING_TOKENS * SESSIONS.filter((s) => s.source === "claude-code").length,
        ),
      },
      sessions: SESSIONS.length,
      first_event: SESSIONS[SESSIONS.length - 1].startedAt,
      last_event: SESSIONS[0].endedAt,
      requests_by_source: bySource,
      skills: SKILLS.map(skillStats),
      ignored_commands: [{ name: "clear", count: 7 }],
    },
    installed_skills: SKILLS.length,
    duplicates: [
      {
        name: "commit-message",
        files: [
          `${HOME}/.claude/skills/commit-message/SKILL.md`,
          `${HOME}/.agents/skills/commit-message/SKILL.md`,
        ],
        identical: true,
      },
    ],
  };
}

export function context(): ContextReport {
  const claude = SESSIONS.filter((s) => s.source === "claude-code");
  const opencode = SESSIONS.filter((s) => s.source === "opencode");
  const row = (
    source: SourceId,
    sessions: DemoSession[],
    kind: ContextRow["kind"],
    owner: string,
    items: number,
    tokens: number,
    project: string | null = null,
  ): ContextRow => {
    const own = sum(sessions, (s) => s.usage.requests);
    return {
      source,
      project,
      kind,
      owner,
      items,
      bytes: tokens * 4,
      tokens: estimate(tokens),
      requests: own,
      overhead_tokens: estimate(tokens * own),
    };
  };
  const rows = [
    row("claude-code", claude, "system-prompt", "built-in", 1, 3100),
    row("claude-code", claude, "skill-listing", "skills", SKILLS.length, LISTING_TOKENS),
    row("claude-code", claude, "agent-listing", "agents", 3, 420),
    ...MCP_SERVERS.flatMap((server) => [
      row(
        "claude-code",
        claude,
        "tool-definition",
        server.name,
        server.tools,
        server.definitionTokens,
      ),
      ...(server.instructionTokens > 0
        ? [row("claude-code", claude, "mcp-instructions", server.name, 1, server.instructionTokens)]
        : []),
    ]),
    ...[...new Set(claude.map((s) => s.project))].map((project) =>
      row(
        "claude-code",
        claude.filter((s) => s.project === project),
        "instruction-file",
        `${project}/CLAUDE.md`,
        1,
        1400,
        project,
      ),
    ),
    row("opencode", opencode, "system-prompt", "built-in", 1, 2600),
    row("opencode", opencode, "tool-listing", "built-in", 14, 1900),
  ];
  const first = (sessions: DemoSession[]) => ({
    sessions: sessions.length,
    total_tokens: sum(sessions, (s) => s.first),
    max_tokens: Math.max(...sessions.map((s) => s.first)),
  });
  return {
    sessions: SESSIONS.length,
    rows: rows.sort((a, b) => b.overhead_tokens.count - a.overhead_tokens.count),
    unavailable: { "copilot-cli": SESSIONS.filter((s) => s.source === "copilot-cli").length },
    first_request: { "claude-code": first(claude), opencode: first(opencode) },
  };
}

export function unused(): UnusedReport {
  return {
    sessions: SESSIONS.length,
    items: [
      ...SKILLS.map((skill) => ({
        kind: "skill" as const,
        name: skill.name,
        project: null,
        clients: CLIENTS,
        uses: loadsOf(skill).length,
        carried: false,
        requests: requests(),
        overhead_tokens: estimate(skill.listing * requests()),
      })),
      ...MCP_SERVERS.map((server) => ({
        kind: "mcp-server" as const,
        name: server.name,
        project: null,
        clients: ["claude-code" as const],
        uses: server.calls,
        carried: false,
        requests: requests(),
        overhead_tokens: estimate(
          (server.definitionTokens + server.instructionTokens) * requests(),
        ),
      })),
    ],
  };
}

export function advice(): AdviceReport {
  const u = usageOf(SESSIONS);
  const total = u.input + u.cache_read + u.cache_write + u.output;
  const count = requests();
  const unusedSkills = SKILLS.filter((s) => loadsOf(s).length === 0);
  const idle = MCP_SERVERS.filter((s) => s.calls === 0);
  const items = (names: { name: string; each: number; detail: string }[]) =>
    names.map((n) => ({
      name: n.name,
      tokens: estimate(n.each * count),
      requests: count,
      detail: n.detail,
    }));
  const finding = (
    rank: number,
    kind: Finding["kind"],
    explanation: string,
    action: string,
    list: Finding["items"],
    saved: number,
    confidence: Finding["impact"]["confidence"] = "estimated",
  ): Finding => ({
    rank,
    kind,
    explanation,
    action,
    count: list.length,
    total: estimate(sum(list, (i) => i.tokens.count)),
    share_of_baseline: null,
    share_of_total_tokens: saved / total,
    items: list,
    notes: ["The sizes are estimates where the client did not report them."],
    impact: { saving: estimate(saved), saving_usd: cachedUsd(saved), confidence },
  });
  const idleItems = items(
    idle.map((s) => ({
      name: s.name,
      each: s.definitionTokens + s.instructionTokens,
      detail: `${s.tools} tools, 0 tool calls`,
    })),
  );
  const unusedItems = items(
    unusedSkills.map((s) => ({
      name: s.name,
      each: s.listing,
      detail: `${s.listing} tokens per request`,
    })),
  );
  const large = SKILLS.filter((s) => s.load > 5000).map((s) => ({
    name: s.name,
    tokens: estimate(s.load),
    requests: loadsOf(s).length,
    detail: `${s.load.toLocaleString("en-US")} tokens per load`,
  }));
  return {
    sessions: SESSIONS.length,
    installed_skills: SKILLS.length,
    baseline_total: estimate(LISTING_TOKENS * count),
    total_tokens: measured(total),
    findings: [
      finding(
        1,
        "costly-mcp-servers",
        "MCP servers put their tool definitions into every request, whether or not a tool is called.",
        "Enable the server only in the projects that need it, or switch it off when it is not in use.",
        idleItems,
        sum(idleItems, (i) => i.tokens.count),
      ),
      finding(
        2,
        "unused-skills",
        "Installed skills that were neither loaded nor used in the period. Their name and description are in the context of every request anyway.",
        "Remove the skill or install it only in the projects that use it.",
        unusedItems,
        sum(unusedItems, (i) => i.tokens.count),
      ),
      finding(
        3,
        "large-bodies",
        "Skills whose body is large stay in the context for the rest of the session once loaded.",
        "Move details into reference files that are read only when needed.",
        large,
        // Half of what the loaded bodies were carried for.
        Math.round(
          sum(SKILLS, (s) =>
            s.load > 5000 ? sum(loadsOf(s), (l) => l.session.requests - l.at) * s.load : 0,
          ) / 2,
        ),
        "inferred",
      ),
    ],
  };
}

export function tips(limit: unknown): TipsReport {
  const cost = sum(SESSIONS, (s) => s.usd);
  const all = advice().findings.map((f) => {
    const saving_usd = f.impact.saving_usd;
    return {
      rank: f.rank,
      kind: f.kind,
      headline: `${f.items.map((i) => i.name).join(", ")}: ~$${saving_usd!.toFixed(2)} in the period`,
      saving: f.impact.saving,
      saving_usd,
      share: saving_usd! / cost,
      confidence: f.impact.confidence,
      action: f.action,
      targets: f.items.map((i) => ({ name: i.name, detail: i.detail, steps: [] })),
      more: 0,
    };
  });
  return {
    period_cost_usd: cost,
    threshold: 0.005,
    tips: all.slice(0, typeof limit === "number" ? limit : 5),
    below_threshold: 0,
  };
}
