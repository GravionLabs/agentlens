// The synthetic history of the demo: every report is derived from these sessions, so the views agree
// with each other. Fixed dates and no randomness: two runs show the same numbers.
import type { SessionSummary, SourceId, TimelineMarker, TimelinePoint } from "../core/types";

/** The fixed "now" of the demo; every session lies in the days before it. */
export const DEMO_NOW = "2026-10-01T12:00:00Z";

export const HOME = "/home/demo";
const WEBSHOP = `${HOME}/projects/webshop`;
const BILLING = `${HOME}/projects/billing-api`;
const DOCS = `${HOME}/projects/docs-site`;

const OPUS = "claude-opus-4-1";
export const SONNET = "claude-sonnet-4-5";
export const HAIKU = "claude-haiku-4-5";
const GPT = "gpt-5";

/** USD per million tokens. */
export interface Price {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
}

export const PRICES: Record<string, Price> = {
  [OPUS]: { input: 15, output: 75, cacheRead: 1.5, cacheWrite: 18.75 },
  [SONNET]: { input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 },
  [HAIKU]: { input: 1, output: 5, cacheRead: 0.1, cacheWrite: 1.25 },
  [GPT]: { input: 1.25, output: 10, cacheRead: 0.125, cacheWrite: 1.25 },
};

export interface Usage {
  requests: number;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
}

export const NO_USAGE: Usage = { requests: 0, input: 0, output: 0, cache_read: 0, cache_write: 0 };

export function addUsage(a: Usage, b: Usage): Usage {
  return {
    requests: a.requests + b.requests,
    input: a.input + b.input,
    output: a.output + b.output,
    cache_read: a.cache_read + b.cache_read,
    cache_write: a.cache_write + b.cache_write,
  };
}

/** One request with a context of `context` tokens; the first one has nothing in the cache yet. */
export function requestUsage(context: number, output: number, first = false): Usage {
  const input = Math.round(context * 0.02);
  const cache_write = first ? context - input : Math.round(context * 0.07);
  return { requests: 1, input, output, cache_write, cache_read: context - input - cache_write };
}

export function cost(model: string, u: Usage): number {
  const p = PRICES[model];
  return (
    (u.input * p.input +
      u.output * p.output +
      u.cache_read * p.cacheRead +
      u.cache_write * p.cacheWrite) /
    1e6
  );
}

export interface SkillSpec {
  name: string;
  /** Tokens of the name and description that every request carries. */
  listing: number;
  /** Tokens a load adds to the context. */
  load: number;
}

/** The installed skills; the last two are never used. */
export const SKILLS: SkillSpec[] = [
  { name: "code-review", listing: 90, load: 2400 },
  { name: "tdd", listing: 70, load: 1800 },
  { name: "commit-message", listing: 45, load: 600 },
  { name: "release-notes", listing: 80, load: 3200 },
  { name: "db-migration", listing: 110, load: 9800 },
  { name: "pdf-export", listing: 140, load: 1500 },
  { name: "legacy-deploy", listing: 160, load: 2100 },
];

export const LISTING_TOKENS = SKILLS.reduce((sum, s) => sum + s.listing, 0);

export interface McpSpec {
  name: string;
  definitionTokens: number;
  instructionTokens: number;
  tools: number;
  /** Tool calls in the period. */
  calls: number;
}

export const MCP_SERVERS: McpSpec[] = [
  { name: "github", definitionTokens: 4200, instructionTokens: 380, tools: 26, calls: 84 },
  { name: "postgres", definitionTokens: 900, instructionTokens: 120, tools: 4, calls: 31 },
  { name: "playwright", definitionTokens: 3600, instructionTokens: 0, tools: 21, calls: 0 },
];

export type Trigger = "model" | "user" | "nested";

export interface AgentRun {
  role: string;
  kind: "agent" | "forked-skill";
  requests: number;
  context: number;
  /** The request of the main agent that started it; default: spread over the start of the session. */
  at?: number;
}

interface Spec {
  source: SourceId;
  id: string;
  project: string;
  model: string;
  /** Days before `DEMO_NOW`, and the UTC hour it started (with a fraction for the minutes). */
  daysAgo: number;
  hour: number;
  requests: number;
  first: number;
  peak: number;
  /** The request at which the context was compacted. */
  compactAt?: number;
  /** Skill, request it was loaded at, who asked for it. */
  skills: [string, number, Trigger][];
  agents?: AgentRun[];
  branch: string;
  issue: string | null;
  commits: number;
  pullRequests: number;
  filesWritten: number;
  filesRead: number;
}

export interface DemoSession extends Spec {
  startedAt: string;
  endedAt: string;
  points: TimelinePoint[];
  markers: TimelineMarker[];
  /** The main agent's requests. */
  main: Usage;
  /** Main agent and subagents. */
  usage: Usage;
  /** USD of the whole session and of its subagents. */
  usd: number;
  subagentUsd: number;
  peakTokens: number;
  /** OpenCode records the cost; for the other clients it is computed from the price table. */
  costMeasured: boolean;
}

const explore = (requests: number): AgentRun => ({
  role: "Explore",
  kind: "agent",
  requests,
  context: 22_000,
});
const reviewer = (requests: number): AgentRun => ({
  role: "code-review",
  kind: "forked-skill",
  requests,
  context: 34_000,
});

const SPECS: Spec[] = [
  {
    source: "claude-code",
    id: "3f9a1c2e-checkout-flow",
    project: WEBSHOP,
    model: SONNET,
    daysAgo: 0,
    hour: 11.25,
    requests: 64,
    first: 24_000,
    peak: 186_000,
    compactAt: 46,
    skills: [
      ["tdd", 3, "model"],
      ["code-review", 51, "user"],
      ["commit-message", 61, "nested"],
    ],
    // The review still runs at `DEMO_NOW`.
    agents: [explore(9), { ...reviewer(12), at: 55 }],
    branch: "feat/412-checkout-flow",
    issue: "412",
    commits: 4,
    pullRequests: 1,
    filesWritten: 11,
    filesRead: 38,
  },
  {
    source: "opencode",
    id: "ses_7b21e0d4-invoice-pdf",
    project: BILLING,
    model: SONNET,
    daysAgo: 0,
    hour: 11.5,
    requests: 31,
    first: 19_000,
    peak: 92_000,
    skills: [
      ["tdd", 2, "model"],
      ["commit-message", 27, "model"],
    ],
    agents: [explore(5)],
    branch: "feat/88-invoice-export",
    issue: "88",
    commits: 2,
    pullRequests: 1,
    filesWritten: 6,
    filesRead: 17,
  },
  {
    source: "copilot-cli",
    id: "c41d9a77-flaky-test",
    project: WEBSHOP,
    model: GPT,
    daysAgo: 0,
    hour: 11.75,
    requests: 22,
    first: 17_000,
    peak: 64_000,
    skills: [["tdd", 2, "model"]],
    branch: "fix/431-flaky-cart-test",
    issue: "431",
    commits: 1,
    pullRequests: 0,
    filesWritten: 2,
    filesRead: 12,
  },
  {
    source: "claude-code",
    id: "8e52b0aa-db-migration",
    project: BILLING,
    model: OPUS,
    daysAgo: 4,
    hour: 9,
    requests: 78,
    first: 27_000,
    peak: 212_000,
    compactAt: 55,
    skills: [
      ["db-migration", 4, "user"],
      ["code-review", 66, "model"],
      ["commit-message", 75, "nested"],
    ],
    agents: [explore(14), reviewer(10)],
    branch: "feat/91-ledger-schema",
    issue: "91",
    commits: 5,
    pullRequests: 1,
    filesWritten: 14,
    filesRead: 52,
  },
  {
    source: "claude-code",
    id: "b0c6f3d1-release-notes",
    project: DOCS,
    model: HAIKU,
    daysAgo: 6,
    hour: 16,
    requests: 12,
    first: 21_000,
    peak: 41_000,
    skills: [["release-notes", 1, "user"]],
    branch: "docs/release-0-9",
    issue: null,
    commits: 1,
    pullRequests: 1,
    filesWritten: 3,
    filesRead: 9,
  },
  {
    source: "opencode",
    id: "ses_1a90cc5f-search-api",
    project: WEBSHOP,
    model: GPT,
    daysAgo: 8,
    hour: 11,
    requests: 44,
    first: 18_000,
    peak: 118_000,
    skills: [
      ["tdd", 3, "model"],
      ["code-review", 38, "user"],
    ],
    agents: [explore(7)],
    branch: "feat/398-product-search",
    issue: "398",
    commits: 3,
    pullRequests: 1,
    filesWritten: 8,
    filesRead: 29,
  },
  {
    source: "copilot-cli",
    id: "e7f20b13-readme",
    project: DOCS,
    model: SONNET,
    daysAgo: 11,
    hour: 14,
    requests: 9,
    first: 15_000,
    peak: 28_000,
    skills: [["commit-message", 7, "model"]],
    branch: "docs/readme",
    issue: null,
    commits: 1,
    pullRequests: 0,
    filesWritten: 1,
    filesRead: 4,
  },
  {
    source: "claude-code",
    id: "5ad4e8c9-payment-retry",
    project: BILLING,
    model: SONNET,
    daysAgo: 15,
    hour: 7,
    requests: 52,
    first: 23_000,
    peak: 147_000,
    skills: [
      ["tdd", 2, "model"],
      ["code-review", 44, "model"],
    ],
    agents: [explore(8)],
    branch: "fix/95-payment-retry",
    issue: "95",
    commits: 2,
    pullRequests: 1,
    filesWritten: 5,
    filesRead: 24,
  },
  {
    source: "opencode",
    id: "ses_c3d81e22-a11y",
    project: WEBSHOP,
    model: SONNET,
    daysAgo: 21,
    hour: 15,
    requests: 27,
    first: 20_000,
    peak: 79_000,
    skills: [["code-review", 22, "user"]],
    branch: "fix/405-a11y-labels",
    issue: "405",
    commits: 2,
    pullRequests: 1,
    filesWritten: 7,
    filesRead: 15,
  },
  {
    source: "copilot-cli",
    id: "19b7c4e0-ci-cache",
    project: BILLING,
    model: GPT,
    daysAgo: 26,
    hour: 9,
    requests: 18,
    first: 16_000,
    peak: 52_000,
    skills: [["commit-message", 15, "model"]],
    branch: "ci/cache-dependencies",
    issue: null,
    commits: 1,
    pullRequests: 1,
    filesWritten: 2,
    filesRead: 6,
  },
];

const HOUR = 3_600_000;
export const SECONDS_PER_REQUEST = 40;

const iso = (ms: number) => new Date(ms).toISOString().replace(".000Z", "Z");

function contextAt(spec: Spec, i: number): number {
  const climbEnd = spec.compactAt ?? spec.requests - 1;
  if (i <= climbEnd) {
    return Math.round(spec.first + ((spec.peak - spec.first) * i) / climbEnd);
  }
  const restart = spec.peak * 0.3;
  const after = (i - climbEnd - 1) / Math.max(1, spec.requests - climbEnd - 1);
  return Math.round(restart + (spec.peak * 0.7 - restart) * after);
}

function build(spec: Spec): DemoSession {
  const day = Date.parse(DEMO_NOW.slice(0, 10) + "T00:00:00Z");
  const start = day - spec.daysAgo * 24 * HOUR + spec.hour * HOUR;
  const at = (i: number) => iso(start + i * SECONDS_PER_REQUEST * 1000);
  const costMeasured = spec.source === "opencode";

  let main = NO_USAGE;
  let mainUsd = 0;
  const points: TimelinePoint[] = [];
  for (let i = 0; i < spec.requests; i++) {
    const context = contextAt(spec, i);
    const output = 250 + ((i * 137) % 900);
    const usage = requestUsage(context, output, i === 0);
    const usd = cost(spec.model, usage);
    main = addUsage(main, usage);
    mainUsd += usd;
    points.push({
      request: i,
      at: at(i),
      context_tokens: context,
      output_tokens: output,
      cost_usd: usd,
      cost_estimated: !costMeasured,
      model: spec.model,
    });
  }

  let usage = main;
  let subagentUsd = 0;
  for (const run of spec.agents ?? []) {
    const u = agentUsage(run);
    usage = addUsage(usage, u);
    subagentUsd += cost(spec.model, u);
  }

  const marker = (request: number, kind: TimelineMarker["kind"]): TimelineMarker => ({
    request,
    at: at(request),
    kind,
  });
  const markers = spec.skills.map(([name, request, trigger]) =>
    marker(request, { type: "skill", name, trigger }),
  );
  if (spec.compactAt !== undefined) {
    markers.push(marker(spec.compactAt + 1, { type: "compaction" }));
  }
  (spec.agents ?? []).forEach((run, i) => {
    markers.push(
      marker(run.at ?? 8 + i * 6, {
        type: "agent-call",
        agent_type: run.role,
        name: null,
        depth: 1,
        duration_ms: run.requests * SECONDS_PER_REQUEST * 1000,
      }),
    );
  });
  if (spec.requests > 40) {
    markers.push(marker(19, { type: "tool-error", tool: "Bash" }));
  }
  markers.sort((a, b) => a.request - b.request);

  return {
    ...spec,
    startedAt: at(0),
    endedAt: at(spec.requests - 1),
    points,
    markers,
    main,
    usage,
    usd: mainUsd + subagentUsd,
    subagentUsd,
    peakTokens: Math.max(...points.map((p) => p.context_tokens)),
    costMeasured,
  };
}

export function agentUsage(run: AgentRun): Usage {
  let usage = NO_USAGE;
  for (let i = 0; i < run.requests; i++) {
    usage = addUsage(usage, requestUsage(run.context, 420, i === 0));
  }
  return usage;
}

/** Newest first. */
export const SESSIONS: readonly DemoSession[] = SPECS.map(build).sort((a, b) =>
  b.startedAt.localeCompare(a.startedAt),
);

export function summary(s: DemoSession): SessionSummary {
  return {
    source: s.source,
    id: s.id,
    project: s.project,
    model: s.model,
    started_at: s.startedAt,
    ended_at: s.endedAt,
    // Main-agent requests, the points of the timeline; subagent runs are counted by the cost views.
    requests: s.requests,
    peak_tokens: s.peakTokens,
    files_written: s.filesWritten,
    files_read: s.filesRead,
    files_measured: s.source !== "copilot-cli",
    ended_in_period: true,
  };
}
