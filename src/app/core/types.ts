// The JSON the Tauri commands return. It mirrors the report types of
// `agentlens-core`; the samples in `samples/` are generated from the Rust side
// and the tests below check that they fit these types.

export type SourceId = "claude-code" | "opencode" | "copilot-cli" | "vscode-copilot" | "otel";

export const SOURCES: { id: SourceId; label: string }[] = [
  { id: "claude-code", label: "Claude Code" },
  { id: "opencode", label: "OpenCode" },
  { id: "copilot-cli", label: "Copilot CLI" },
  { id: "vscode-copilot", label: "VS Code Copilot" },
];

export interface Filters {
  since: string | null;
  /** Upper bound of the period, same forms as `since`; the period is [since, until). */
  until: string | null;
  /** IANA name of the zone of dates and days; null is the system's. */
  tz: string | null;
  sources: SourceId[];
  project: string | null;
  /** Only sessions that started a run of one of these roles; empty means all. */
  roles: string[];
}

export interface Answer<T> {
  /** The version of the layout of `data`; raised when a field is renamed, removed or retyped. */
  schema_version: number;
  data: T;
  warnings: number;
  errors: string[];
}

/** A token count and whether the client measured it. */
export interface Tokens {
  count: number;
  measured: boolean;
}

export interface SourceOverview {
  source: SourceId;
  found: boolean;
  roots: string[];
  note: string | null;
  sessions: number;
  events: number;
  warnings: number;
  errors: string[];
}

export interface UsageSum {
  requests: number;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
}

export interface SkillStats {
  name: string;
  in_inventory: boolean;
  clients: SourceId[];
  invocations: number;
  /** Tool calls that read or ran files in the skill's folder without loading it. */
  file_uses: number;
  sessions: number;
  projects: string[];
  first_used: string | null;
  last_used: string | null;
  triggers: { model: number; user: number; nested: number };
  by_source: Partial<Record<SourceId, number>>;
  uses_by_day: Record<string, number>;
  load: Tokens;
  unknown_loads: number;
  carry: { requests: number; tokens: Tokens; cache_read_tokens: number; uncached_tokens: number };
  follow_on: UsageSum;
  attributed: UsageSum;
  baseline: { requests: number; tokens: Tokens };
  /** Signals of main-agent loads; hints, not proof. */
  quality: QualitySignals;
}

export interface QualitySignals {
  repeat_loads: number;
  misfires: number;
  compactions_soon: number;
  follow_on_calls: number;
  follow_on_errors: number;
  baseline_calls: number;
  baseline_errors: number;
  follow_on_retry_loops: number;
}

export interface SessionContext {
  id: string;
  project: string | null;
  requests: number;
  average_context: number;
}

export interface PeriodTotals {
  requests: number;
  subagent_requests: number;
  tokens: number;
  context_tokens: number;
  large_context_requests: number;
  measured: boolean;
  largest_sessions: SessionContext[];
  /** Sessions in which the client reported its skill listing, and the listing tokens added up. */
  listing_sessions: number;
  listing_tokens: Tokens;
}

export interface SkillReport {
  totals: PeriodTotals;
  sessions: number;
  first_event: string | null;
  last_event: string | null;
  requests_by_source: Partial<Record<SourceId, number>>;
  skills: SkillStats[];
  ignored_commands: { name: string; count: number }[];
}

export type FindingKind =
  | "unused-skills"
  | "listed-but-loaded-by-hand"
  | "costly-descriptions"
  | "used-but-not-installed"
  | "large-bodies"
  | "large-context"
  | "costly-mcp-servers"
  | "context-size"
  | "retry-loops"
  | "model-mix"
  | "delegation"
  | "context-hygiene"
  | "cache-expiry"
  | "skill-quality"
  | "stuck-session"
  | "no-outcome";

export interface Reference {
  kind: "agent" | "command" | "skill";
  name: string;
}

export interface AdviceItem {
  /** Unused skills only: the agents, commands and skills whose files name it. */
  referenced_by?: Reference[];
  /** Context size: `name` is a label (project folder and id start); this is the full session id. */
  session_id?: string;
  name: string;
  tokens: Tokens;
  requests: number;
  detail: string;
}

/** How sure the saving of a finding is; `inferred` rests on an assumption. */
export type Confidence = "measured" | "estimated" | "inferred";

/** What the finding's action could have saved in the period. */
export interface Impact {
  saving: Tokens;
  /** Always an estimate (computed from the price table); null without a price or a saving. */
  saving_usd: number | null;
  confidence: Confidence;
}

export interface Finding {
  /** 1 for the largest saving; the findings come in this order. */
  rank: number;
  kind: FindingKind;
  explanation: string;
  action: string;
  count: number;
  total: Tokens | null;
  share_of_baseline: number | null;
  share_of_total_tokens: number | null;
  items: AdviceItem[];
  notes: string[];
  impact: Impact;
}

export interface AdviceReport {
  sessions: number;
  installed_skills: number;
  baseline_total: Tokens;
  total_tokens: Tokens;
  findings: Finding[];
}

/** A ready change for one client, only where the client documents the syntax. */
export interface TipStep {
  client: string;
  file: string | null;
  change: string;
}

export interface TipTarget {
  name: string;
  detail: string;
  steps: TipStep[];
}

export interface Tip {
  /** The rank of the finding in the advice report. */
  rank: number;
  kind: FindingKind;
  headline: string;
  saving: Tokens;
  saving_usd: number | null;
  /** The saving over the period's cost (over the weighted tokens without prices). */
  share: number | null;
  confidence: Confidence;
  action: string;
  targets: TipTarget[];
  /** Items of the finding that are not listed. */
  more: number;
}

export interface TipsReport {
  period_cost_usd: number | null;
  threshold: number;
  tips: Tip[];
  below_threshold: number;
}

export type Verdict = "improved" | "unchanged" | "worse" | "too-little-data";

/** resolved: gone after the date; open: still there; unknown: not listed, but the items are cut. */
export type TargetStatus = "resolved" | "open" | "unknown";

export interface TargetCheck {
  name: string;
  status: TargetStatus;
}

export type CheckUnit = "usd" | "tokens";

export interface TipCheckEntry {
  /** The tip as it was before the date. */
  tip: Tip;
  /** The unit of the per-1,000-request and per-day figures. */
  unit: CheckUnit;
  /** The saving per 1,000 requests: in ~USD where both windows are priced, else in weighted tokens. */
  before_per_1k: number | null;
  after_per_1k: number | null;
  before_per_day: number | null;
  after_per_day: number | null;
  change_pct: number | null;
  verdict: Verdict;
  targets: TargetCheck[];
}

/** `tips` with `changed_at`: `windows.current` is after the date, `windows.against` before it. */
export interface TipCheck {
  windows: TrendWindows;
  checks: TipCheckEntry[];
  /** Tips after the date whose finding was no tip before; no verdict. */
  new: Tip[];
}

export interface SkillsData {
  report: SkillReport;
  installed_skills: number;
  duplicates: { name: string; files: string[]; identical: boolean }[];
}

export type ContextKind =
  | "tool-listing"
  | "tool-definition"
  | "mcp-instructions"
  | "agent-listing"
  | "skill-listing"
  | "system-prompt"
  | "instruction-file";

export interface ContextRow {
  source: SourceId;
  project: string | null;
  kind: ContextKind;
  owner: string;
  items: number;
  bytes: number;
  tokens: Tokens;
  requests: number;
  overhead_tokens: Tokens;
}

export interface ContextReport {
  sessions: number;
  rows: ContextRow[];
  unavailable: Partial<Record<SourceId, number>>;
  first_request: Partial<
    Record<SourceId, { sessions: number; total_tokens: number; max_tokens: number }>
  >;
}

export type UnusedKind = "skill" | "agent" | "mcp-server";

export interface UnusedItem {
  kind: UnusedKind;
  name: string;
  project: string | null;
  clients: SourceId[];
  uses: number;
  /** A skill loaded before the period that a request in it still had in its context: not unused. */
  carried: boolean;
  requests: number;
  overhead_tokens: Tokens | null;
  /** Unused skills only: the agents, commands and skills whose files name it. */
  referenced_by?: Reference[];
}

export interface UnusedReport {
  sessions: number;
  items: UnusedItem[];
}

export interface TrendWindow {
  since: string;
  until: string;
  sessions: number;
}

export interface TrendWindows {
  current: TrendWindow;
  /** The comparison window. */
  against: TrendWindow;
  /** The windows differ in length: counts are per-day values. */
  normalized: boolean;
}

/** A figure in the comparison window (`before`) and the current one (`after`). */
export interface Delta {
  before: number | null;
  after: number | null;
  /** `null` when either window has no sessions. */
  change: number | null;
  /** In percent of `before`; `null` when `before` is 0. */
  change_pct: number | null;
  /** `false` when either value was estimated. */
  measured: boolean;
}

export interface SkillTrend {
  name: string;
  status: "new" | "gone" | "both";
  loads: Delta;
  overhead_tokens: Delta;
}

export interface TrendReport {
  windows: TrendWindows;
  volume: {
    sessions: Delta;
    requests: Delta;
    subagent_requests: Delta;
    tokens: Delta;
    context_tokens: Delta;
    large_context_requests: Delta;
  };
  cost: { measured_usd: Delta; estimated_usd: Delta; unpriced_requests: Delta };
  efficiency: { cache_hit_rate: Delta; subagent_share: Delta };
  errors: { tool_calls: Delta; failed_calls: Delta; retry_loops: Delta };
  skills: SkillTrend[];
}

export interface SessionGrowth {
  source: SourceId;
  session: string;
  project: string | null;
  model: string | null;
  requests: number;
  first_tokens: number;
  last_tokens: number;
  peak_tokens: number;
  compactions: number[];
  window: number | null;
  window_basis: "documented" | "observed-compaction" | null;
  near_limit: boolean;
  /** Distinct files written; `null` for a source that does not record files (never 0). */
  files_written: number | null;
  /** Distinct files read; always from tool calls (at least that many). */
  files_read: number | null;
  /** `files_written` is the client's own list; otherwise it is from tool calls (at least that many). */
  files_measured: boolean;
  /** The session ends in the period, so that its context sizes, limit and files belong to it. */
  ended_in_period: boolean;
}

export interface ToolErrors {
  source: SourceId;
  tool: string;
  calls: number;
  errors: number;
  unknown: number;
  loops: number;
}

export interface RetryLoop {
  source: SourceId;
  session: string;
  tool: string;
  input: string | null;
  calls: number;
  errors: number;
}

export interface HookStats {
  source: SourceId;
  hook: string;
  runs: number;
  failures: number;
  unknown: number;
  total_ms: number;
}

export interface PermissionStats {
  source: SourceId;
  prompts: number;
  answered: number;
  total_wait_ms: number;
}

export interface FlowData {
  growth: { sessions: SessionGrowth[] };
  errors: { tools: ToolErrors[]; loops: RetryLoop[] };
  hooks: {
    hooks: HookStats[];
    permissions: PermissionStats[];
    unavailable: Partial<Record<SourceId, number>>;
  };
  calls: CallGraph;
}

/** Where the issue number of a session comes from, in the order they are tried. */
export type IssueSource = "branch" | "commit";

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
  /** AI credits (Copilot CLI), measured; their own unit, never USD and never in the cost. */
  ai_credits: number;
  /** Only when grouped by issue; the weakest source of the row's sessions. */
  issue_source?: IssueSource;
  /**
   * Commits of the row's sessions that end in the period. Absent when grouped by model and when none
   * of them comes from a source that records them (n/a, never 0).
   */
  commits?: number | null;
  pull_requests?: number | null;
  /** Every session that delivered something had it recorded by the client; else tool calls. */
  outcome_measured?: boolean | null;
  /** Sessions of sources without commit data were left out of the counts. */
  outcome_partial?: boolean;
  /**
   * The whole cost of the sessions that end in the period, per commit; absent without a commit or
   * without a price (n/a, never 0).
   */
  usd_per_commit?: number | null;
  usd_per_pull_request?: number | null;
  /** A part of the cost behind the two cost per result values is estimated; absent when not. */
  outcome_cost_estimated?: boolean;
  /** Models whose computed cost used another version's price, with its key; absent without one. */
  priced_as?: Record<string, string>;
}

export interface WhatIfRow {
  model: string;
  requests: number;
  actual_usd: number;
  what_if_usd: number;
  excluded_requests: number;
}

export interface WithoutRow {
  item: string;
  kind: "skill" | "agent" | "mcp-server";
  installations: number;
  requests: number;
  /** Always an estimate. */
  tokens: Tokens;
  cost_usd: number;
  /** Requests that carried tokens of the item but have no price. */
  unpriced_requests: number;
  detail: string;
}

export interface WithoutReport {
  rows: WithoutRow[];
  total: {
    requests: number;
    tokens: Tokens;
    cost_usd: number;
    unpriced_requests: number;
  };
  notes: string[];
  /** Items that matched nothing installed. */
  warnings: string[];
}

/**
 * What the requests of one session in the period cost. Duration, peak context, commits, pull requests
 * and the cost per result are those of the whole session.
 */
export interface SessionCost {
  source: SourceId;
  session: string;
  project: string | null;
  started_at: string | null;
  duration_ms: number | null;
  issue: string | null;
  issue_source: IssueSource | null;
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
  /** AI credits (Copilot CLI), measured; their own unit, never USD and never in the cost. */
  ai_credits: number;
  /** Commits of the session; `null` for a source that does not record them (never 0). */
  commits: number | null;
  pull_requests: number | null;
  /** The client recorded the two counts; otherwise they come from tool calls (at least that many). */
  outcome_measured: boolean;
  usd_per_commit?: number | null;
  usd_per_pull_request?: number | null;
  /** As `CostRow.outcome_cost_estimated`. */
  outcome_cost_estimated?: boolean;
  /** The session ends in the period; otherwise its session-level figures are shown as n/a. */
  ended_in_period: boolean;
  /** As `CostRow.priced_as`. */
  priced_as?: Record<string, string>;
}

export interface CostData {
  report: {
    rows: CostRow[];
    total: CostRow;
    unpriced_models: Record<string, number>;
    /** Absent when no computed cost used another version's price. */
    priced_as_models?: Record<string, { priced_as: string; requests: number }>;
    /** Only with `by: "session"`. */
    sessions?: SessionCost[];
  };
  what_if: { target: string; rows: WhatIfRow[]; total: WhatIfRow } | null;
  /** Set when `without` named items. */
  without: WithoutReport | null;
}

export interface CacheRow {
  key: string;
  source: SourceId;
  requests: number;
  input: number;
  cache_read: number;
  cache_write: number;
  hit_rate: number | null;
}

export interface SubagentShare {
  source: SourceId;
  requests: number;
  subagent_requests: number;
  tokens: number;
  subagent_tokens: number;
  usd: number;
  subagent_usd: number;
  unpriced_requests: number;
}

export type RoleKind = "main" | "skill" | "workflow-phase" | "agent-type" | "unknown";

export interface RoleRow {
  role: string;
  kind: RoleKind;
  runs: number;
  requests: number;
  requests_per_run: number;
  input: number;
  cache_read: number;
  cache_write: number;
  output: number;
  usd: number | null;
  usd_per_run: number | null;
  cost_measured: boolean;
  unpriced_requests: number;
  models: string[];
  first_request_context: Tokens;
  uncached_after_first: Tokens;
  hit_rate: number | null;
}

export interface EfficiencyReport {
  cache: CacheRow[];
  subagents: SubagentShare[];
  roles: RoleRow[];
}

/** How the memory behind a peak was counted; `mixed` holds both kinds. */
export type PeakKind = "pss" | "rss" | "mixed";

export interface PeakMemory {
  bytes: number;
  kind: PeakKind;
  /** `false` if a sample behind the peak did not name its session. */
  measured: boolean;
}

/** CPU time, estimated from the CPU load and the sample interval. */
export interface CpuTime {
  millis: number;
  measured: boolean;
}

export interface SampleRange {
  count: number;
  from: string;
  to: string;
  measured: boolean;
}

export interface ResourceRow {
  key: string;
  sessions: number;
  sessions_with_data: number;
  /** `null`, like `cpu_time` and `samples`, when no session of the group has samples. */
  peak_memory: PeakMemory | null;
  cpu_time: CpuTime | null;
  samples: SampleRange | null;
}

export interface CommandRow {
  /** The program only, never its arguments. */
  command: string;
  peak_memory: PeakMemory;
  cpu_time: CpuTime;
  sessions: number;
}

export interface ResourceReport {
  rows: ResourceRow[];
  commands: CommandRow[];
  sessions: number;
  sessions_with_data: number;
  sessions_without_data: number;
  notes: string[];
}

export interface SourceStats {
  source: SourceId;
  sessions: number;
  requests: number | null;
  input_tokens: number | null;
  output_tokens: number | null;
  cache_hit_rate: number | null;
  tool_calls: number;
  tool_errors: number;
  tool_error_rate: number | null;
  skill_invocations: number;
  skill_overhead_tokens: Tokens | null;
  total_duration_ms: number | null;
  mean_session_ms: number | null;
}

export interface CompareReport {
  sources: SourceStats[];
}

export interface SessionSummary {
  source: SourceId;
  id: string;
  project: string | null;
  model: string | null;
  started_at: string | null;
  ended_at: string | null;
  requests: number;
  peak_tokens: number;
  files_written: number | null;
  files_read: number | null;
  files_measured: boolean;
  /** The session ends in the period, so that its peak context and files belong to it. */
  ended_in_period: boolean;
}

export interface TimelinePoint {
  request: number;
  at: string | null;
  context_tokens: number;
  output_tokens: number;
  cost_usd: number | null;
  cost_estimated: boolean;
  /** The request's model, else the session's. */
  model?: string | null;
}

export type MarkerKind =
  | { type: "skill"; name: string; trigger: "model" | "user" | "nested" }
  | { type: "compaction" }
  | { type: "tool-error"; tool: string }
  | { type: "hook-failed"; hook: string }
  | { type: "permission-prompt"; wait_ms: number | null }
  | { type: "model-switch"; from: string; to: string }
  | {
      type: "agent-call";
      agent_type: string | null;
      name: string | null;
      depth: number | null;
      duration_ms: number | null;
    };

export interface TimelineMarker {
  request: number;
  at: string | null;
  kind: MarkerKind;
}

export interface Timeline {
  session: SessionSummary;
  points: TimelinePoint[];
  markers: TimelineMarker[];
  thinned_from: number | null;
}

/** One agent of a call tree. */
export interface CallNode {
  /** null for the main agent. */
  agent_id: string | null;
  kind: "main" | "agent" | "forked-skill" | "skill-load" | "compaction" | "tool-calls";
  /** The key of the efficiency roles table. */
  role: string;
  agent_type: string | null;
  depth: number | null;
  model: string | null;
  started_at: string | null;
  /** null without an end. */
  duration_ms: number | null;
  /** false: the caller of the run is unknown and it hangs under the main agent. */
  linked: boolean;
  /** Own figures only; for the root the requests without a run. */
  requests: number;
  input: number;
  cache_read: number;
  cache_write: number;
  output: number;
  /** Every request of the node was measured. */
  measured: boolean;
  usd_measured: number;
  usd_estimated: number;
  unpriced_requests: number;
  /** Detail nodes: the tool or skill name; absent on a merged summary node. */
  name?: string;
  /** Detail nodes: the number of calls or loads. */
  count?: number;
  /** `tool-calls`: the failed calls. */
  failed?: number;
  /** `skill-load`: how the skill was started; absent on a merged node. */
  trigger?: "model" | "user" | "nested";
  /** `skill-load`: the estimated tokens of the content (never measured). */
  tokens_estimated?: number;
  children: CallNode[];
}

/** The call tree of one session (`call_tree`). */
export interface CallTree {
  source: string;
  session: string;
  /** The number of nodes before thinning; null if the tree was not thinned. */
  thinned_from: number | null;
  root: CallNode;
}

/** A node of the call graph: the main agent or a role. */
export interface GraphNode {
  role: string;
  kind: "main" | "agent" | "forked-skill";
  /** Runs of this role started over the period. */
  runs: number;
}

/** The runs of role `to` that `from` started (`linked: false`: the caller is unknown). */
export interface CallEdge {
  from: string;
  to: string;
  linked: boolean;
  runs: number;
  sessions: number;
  requests: number;
  input: number;
  cache_read: number;
  cache_write: number;
  output: number;
  measured: boolean;
  usd_measured: number;
  usd_estimated: number;
  unpriced_requests: number;
}

/** Which agent or skill started which over a period (`flow.calls`), edges by cost. */
export interface CallGraph {
  nodes: GraphNode[];
  edges: CallEdge[];
}

/** A newer release than the running application. */
export type CliToolMethod = "symlink" | "copy" | "user_path" | "unsupported";
export type CliToolState = "missing" | "installed" | "stale" | "foreign";
export type CliToolAction =
  | "created"
  | "repaired"
  | "kept"
  | "removed"
  | "absent"
  | "skipped_foreign"
  | "failed";

/** One command line tool: where its link goes and what is there now. */
export interface CliTool {
  name: string;
  path: string;
  target: string;
  state: CliToolState;
  /** What the call did; null for the status. */
  action: CliToolAction | null;
  error: string | null;
}

/** The line to add to a shell profile so that the tools folder is on PATH. */
export interface ProfileLine {
  shell: string;
  file: string;
  line: string;
}

/** The state of the command line tools (answer of cli_tools_status, _install and _remove). */
export interface CliTools {
  supported: boolean;
  /** Whether the application should show the action (macOS, AppImage and Windows). */
  offered: boolean;
  /** user_path (Windows): dir is the install directory and goes on the user PATH, nothing is linked. */
  method: CliToolMethod;
  dir: string;
  created_dir: boolean;
  /**
   * Whether dir is on the PATH of the application process (a shell's PATH can differ); for user_path
   * whether it is an entry of the user PATH.
   */
  on_path: boolean;
  profile_lines: ProfileLine[];
  tools: CliTool[];
  /** Files in the way that AgentLens did not create; for user_path other folders on PATH with the CLI. */
  foreign: string[];
  note: string | null;
  /** Why the whole call did nothing (for example a temporary location of the application). */
  error: string | null;
}

/** `unknown`: the window has requests and none of them has a price. */
export type BudgetState = "ok" | "warning" | "exceeded" | "unknown";

/** One budget of `budgets.json` and what its current window `[since, until)` has used of it. */
export interface BudgetUse {
  name: string;
  per: "day" | "week" | "month";
  amount_usd: number;
  source: SourceId | null;
  project: string | null;
  warn_at_percent: number;
  since: string;
  until: string;
  requests: number;
  measured_usd: number;
  estimated_usd: number;
  /** An estimate as soon as `estimated_usd` is above 0; null if the cost is unknown. */
  used_percent: number | null;
  /** Always an estimate; null if the cost is unknown or the window has only just started. */
  projected_usd: number | null;
  state: BudgetState;
  unpriced_requests: number;
  unpriced_models: Record<string, number>;
  premium_requests: number;
  ai_credits: number;
}

export interface BudgetReport {
  /** In the order of the file. */
  budgets: BudgetUse[];
}

/** The sessions with activity in the last minutes (`live`). */
export interface LiveReport {
  /** The instant the report is for. */
  at: string;
  since: string;
  /** The most recently active first. */
  sessions: LiveSession[];
}

/** One active session; the tokens and the cost are totals of the whole session with its subagents. */
export interface LiveSession {
  source: SourceId;
  id: string;
  project: string | null;
  worktree: string | null;
  branch: string | null;
  /** The model of the latest main-agent request. */
  model: string | null;
  started_at: string | null;
  last_event_at: string;
  requests: number;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  measured_usd: number;
  estimated_usd: number;
  unpriced_requests: number;
  ai_credits: number;
  context_tokens: number | null;
  context_window: number | null;
  /** 0 to 1. */
  context_share: number | null;
  /** `null` for a source that records no runs. */
  running_subagents: { count: number; measured: boolean } | null;
}
