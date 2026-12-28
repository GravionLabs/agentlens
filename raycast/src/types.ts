// The JSON of `agentlens`, limited to the fields the extension uses. It mirrors
// `src/app/core/types.ts` of the application; fields that are not listed here are ignored.

/** One of the known values, or one a later release of AgentLens adds. */
type OpenEnum<Known extends string> = Known | (string & {});

export type SourceId = OpenEnum<
  "claude-code" | "opencode" | "copilot-cli" | "vscode-copilot" | "otel"
>;

/** A token count and whether the client measured it. */
export interface Tokens {
  count: number;
  measured: boolean;
}

export interface CostRow {
  key: string;
  requests: number;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  measured_usd: number;
  estimated_usd: number;
  unpriced_requests: number;
  premium_requests: number;
}

export interface SessionCost {
  source: SourceId;
  session: string;
  project: string | null;
  started_at: string | null;
  duration_ms: number | null;
  issue: string | null;
  models: string[];
  requests: number;
  main_requests: number;
  peak_context: number;
  input: number;
  cache_read: number;
  cache_write: number;
  output: number;
  measured_usd: number;
  estimated_usd: number;
  unpriced_requests: number;
  subagent_usd: number;
  /** `false`: duration and peak context are not of the period. Absent in an older AgentLens. */
  ended_in_period?: boolean;
  /** Model to the price key that stood in for it; absent when there is none. */
  priced_as?: Record<string, string>;
}

/** `agentlens cost`. */
export interface CostReport {
  rows: CostRow[];
  total: CostRow;
  /** Only with `--by session`; absent, not empty, when the period has no session. */
  sessions?: SessionCost[];
}

export interface SkillStats {
  name: string;
  clients: SourceId[];
  invocations: number;
  /** Tool calls that read or ran files in the skill's folder without loading it. */
  file_uses: number;
  sessions: number;
  projects: string[];
  last_used: string | null;
  load: Tokens;
  carry: { tokens: Tokens };
  baseline: { tokens: Tokens };
}

/** `agentlens skills`. */
export interface SkillReport {
  sessions: number;
  skills: SkillStats[];
}

export interface UnusedItem {
  kind: OpenEnum<"skill" | "agent" | "mcp-server">;
  name: string;
  project: string | null;
  clients: SourceId[];
  uses: number;
  requests: number;
  overhead_tokens: Tokens | null;
}

/** `agentlens unused`. */
export interface UnusedReport {
  sessions: number;
  items: UnusedItem[];
}

/** The report each command of `agentlens` prints. */
export interface Reports {
  cost: CostReport;
  skills: SkillReport;
  unused: UnusedReport;
}
