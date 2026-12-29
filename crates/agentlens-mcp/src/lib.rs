//! The MCP server of AgentLens: the analyses of `agentlens-core` as read-only tools.
//!
//! One tool per analysis. Each takes the filter of the CLI (period, sources, project) and the options
//! of its view (`budget` only the time zone), and returns what the application shows: the report types of the core as structured
//! JSON with the `measured` flags and the warnings of reading the sessions. The tools only read; they
//! never write, delete or call out. Prompts and file contents are not part of any report.

use std::sync::Arc;

use agentlens_core::analyzers::resources::DEFAULT_TOP;
use agentlens_core::api::{self, Answer, Context, Filters};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, ErrorData, GetPromptResult, Implementation, ListResourcesResult,
    PaginatedRequestParams, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities, ServerConfig,
};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use rmcp::{
    RoleServer, ServerHandler, prompt, prompt_handler, prompt_router, tool, tool_handler,
    tool_router,
};
use serde::{Deserialize, Serialize};

/// The filter every analysis takes, like `--since`, `--until`, `--source`, `--project` and `--session` of the CLI.
/// The period is `[since, until)`; both take `30d`, `12h`, `4w` (counted back from now), a date
/// (`2026-10-01`, midnight in the zone `tz`) or an RFC 3339 instant.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Query {
    /// A duration (`30d`, `12h`, `4w`), a date (`2026-10-01`) or an RFC 3339 instant. Empty: all sessions.
    /// The tools count what happened in the period (requests, events, samples), also of a session that started
    /// before it or goes on after it; `timeline` and `call_tree` find a session with an event in it and show it
    /// complete. `trend`, and `tips` with `changed_at`, count a session in each of the two windows it made a
    /// request in, with the requests of that window.
    pub since: Option<String>,
    /// The end of the period, excluded: `30d`, `12h`, `4w` count back from now, a date
    /// (`2026-10-01`) is midnight in the zone `tz`, or an RFC 3339 instant. With `since` this is a closed period
    /// (`until` must be later). What the end selects in each tool is said at `since`. Empty: no upper bound.
    pub until: Option<String>,
    /// IANA time zone name (`Europe/Zurich`) of dates and days. Empty: the zone of the system.
    pub tz: Option<String>,
    /// Source ids: `claude-code`, `opencode`, `copilot-cli`, `vscode-copilot`. Empty: all.
    pub sources: Option<Vec<String>>,
    /// Only sessions that ran in this directory or below it.
    pub project: Option<String>,
    /// Only the session with this id (Claude Code `session_id`, OpenCode session id). Unknown id: empty result.
    pub session: Option<String>,
}

impl Query {
    fn filters(&self) -> Filters {
        Filters {
            since: self.since.clone(),
            until: self.until.clone(),
            tz: self.tz.clone(),
            sources: self.sources.clone().unwrap_or_default(),
            project: self
                .project
                .as_ref()
                .filter(|p| !p.trim().is_empty())
                .map(Into::into),
            session: self
                .session
                .iter()
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .collect(),
            roles: Vec::new(),
        }
    }

    fn filters_with_roles(&self, role: &Option<Vec<String>>) -> Filters {
        Filters {
            roles: role.clone().unwrap_or_default(),
            ..self.filters()
        }
    }
}

/// The filter plus the `role` filter, for the analyses that take one (`flow`, `compare`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct RoleQuery {
    #[serde(flatten)]
    pub query: Query,
    /// Only sessions that started a run of one of these roles: the keys of the `roles` table of the
    /// efficiency tool (forked skill name, else workflow phase, else agent type). Empty: all sessions.
    pub role: Option<Vec<String>>,
}

impl RoleQuery {
    fn filters(&self) -> Filters {
        self.query.filters_with_roles(&self.role)
    }
}

/// The cost analysis: the filter, a grouping and an optional what-if model.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct CostQuery {
    #[serde(flatten)]
    pub query: Query,
    /// Grouping: `model` (default), `project`, `branch`, `issue`, `session` or `day`.
    pub by: Option<String>,
    /// A model id prefix: what the usage would have cost with that model.
    pub what_if: Option<String>,
    /// Items to take out, as `skill:NAME`, `agent:NAME` or `mcp-server:NAME`: the estimated tokens and
    /// cost their listing adds to the requests (`without` in the result). Empty: none.
    #[serde(default)]
    pub without: Vec<String>,
    /// Only sessions that started a run of one of these roles: the keys of the `roles` table of the
    /// efficiency tool (forked skill name, else workflow phase, else agent type). Empty: all sessions.
    pub role: Option<Vec<String>>,
}

/// The resources analysis: the filter, the grouping and how many commands to list.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ResourcesQuery {
    #[serde(flatten)]
    pub query: Query,
    /// Grouping: `session` (default), `project`, `branch` or `issue`.
    pub by: Option<String>,
    /// How many commands to list, by peak memory. Default: 25; 0: all.
    pub top: Option<usize>,
}

/// The current session: its id, or the directory it runs in.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct StatusQuery {
    /// The session id (Claude Code `session_id`, OpenCode session id): that session, whatever its
    /// directory or age. Needed when several sessions run in one directory.
    pub session: Option<String>,
    /// The source id of the session (`claude-code`, `opencode`, `copilot-cli`, `vscode-copilot`);
    /// needed when several sources have the id. Empty: all.
    pub source: Option<String>,
    /// Without `session`: the directory the session runs in. Empty: the directory the server runs in.
    pub directory: Option<String>,
}

/// The budgets: only the zone, because the budgets define the window and the selection.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct BudgetQuery {
    /// IANA time zone name (`Europe/Zurich`) the windows start in. Empty: the zone of the system.
    pub tz: Option<String>,
}

/// The efficiency analysis: the filter and the grouping of the cache table.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EfficiencyQuery {
    #[serde(flatten)]
    pub query: Query,
    /// Grouping of the cache table: `session` (default), `project` or `source`.
    pub by: Option<String>,
    /// Only sessions that started a run of one of these roles: the keys of the `roles` table of the
    /// efficiency tool (forked skill name, else workflow phase, else agent type). Empty: all sessions.
    pub role: Option<Vec<String>>,
}

/// The trend: the filter (the current period) and the window to compare it with.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TrendQuery {
    #[serde(flatten)]
    pub query: Query,
    /// The comparison window as `SINCE..UNTIL`, each bound in the forms of `since` (`2026-09-01..2026-10-01`).
    /// Empty: the window of the same length right before the period. It must not overlap the period.
    pub against: Option<String>,
}

/// One session of the timeline.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TimelineQuery {
    #[serde(flatten)]
    pub query: Query,
    /// The source id of the session, as listed by the `sessions` tool.
    pub source: String,
    /// The session id, as listed by the `sessions` tool.
    pub id: String,
}

/// The glossary of the application and the guide, made from the same source (`glossary.ts`).
const GLOSSARY: &str = include_str!("../../../docs/guide/glossary.md");
/// Where the glossary is served.
pub const GLOSSARY_URI: &str = "agentlens://glossary";

/// The tips analysis: the filter and how many tips to return.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TipsQuery {
    #[serde(flatten)]
    pub query: Query,
    /// How many tips to return, at most. Default: 5.
    pub limit: Option<usize>,
    /// Check whether a change paid off: a date (`2026-10-01`), a duration (`14d`) or an RFC 3339 instant.
    /// Returns the tips of the window before it with a verdict each, compared with the same findings in the
    /// window after it (up to `until`, default now). `since` is ignored then.
    pub changed_at: Option<String>,
}

/// What the `tips` prompt asks for.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TipsPrompt {
    /// How far back to look: a duration (`30d`, `4w`) or a date. Default: 30d.
    pub since: Option<String>,
}

/// What the `optimize-skills` prompt asks for.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct OptimizeSkills {
    /// How far back to look: a duration (`30d`, `4w`) or a date. Default: 30d.
    pub since: Option<String>,
}

/// The server: holds the sessions it has read for a few minutes, like the application.
#[derive(Clone)]
pub struct AgentLensServer {
    ctx: Arc<Context>,
}

impl AgentLensServer {
    pub fn new(ctx: Context) -> Self {
        Self { ctx: Arc::new(ctx) }
    }

    /// Reads the client files of the current user.
    pub fn system() -> Result<Self, String> {
        Ok(Self::new(Context::system()?))
    }

    /// Runs an analysis off the async threads and turns its answer into a tool result. A failure of
    /// the analysis (a bad filter, a missing price) is a tool-level error the agent can read.
    async fn run<T, F>(&self, analysis: F) -> CallToolResult
    where
        T: Serialize + Send + 'static,
        F: FnOnce(&Context) -> Result<Answer<T>, String> + Send + 'static,
    {
        let ctx = Arc::clone(&self.ctx);
        match tokio::task::spawn_blocking(move || analysis(&ctx)).await {
            Ok(Ok(answer)) => match serde_json::to_value(&answer) {
                Ok(value) => CallToolResult::structured(value),
                Err(e) => failure(format!("cannot write the result: {e}")),
            },
            Ok(Err(message)) => failure(message),
            Err(e) => failure(format!("the analysis stopped unexpectedly: {e}")),
        }
    }
}

fn failure(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[tool_router]
impl AgentLensServer {
    #[tool(
        description = "Which coding agents left sessions on this machine: per source whether it was found, where, and how many sessions and events were read; a period counts the events made in it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn sources(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::overview(c, &f)).await
    }

    #[tool(
        description = "Skills: uses, sessions, load, carry and baseline tokens, and the overhead per skill. `load`, `baseline.tokens` and `carry.tokens` are objects with a `measured` flag (carry is always an estimate); `file_uses` counts tool calls on the skill's files. The fields are explained in the resource agentlens://glossary.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn skills(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::skills(c, &f)).await
    }

    #[tool(
        description = "What to change to save tokens, as findings with the numbers they rest on: installed skills nobody used (neither loaded nor through their files) and what their listing costs, the costliest descriptions, skills loaded but no longer installed, large skill bodies that stay in the context, and the skills after which the work ran on the largest context. Each finding has an explanation, a general action, `items` with a `tokens` count that carries a `measured` flag, and notes on what it cannot know. No model is involved. The field names are explained in the resource agentlens://glossary.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn advice(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::advice(c, &f)).await
    }

    #[tool(
        description = "The few advice findings that pay most (each saves at least `threshold`, 0.5 %, of the period's cost), one line each: `headline`, the saving in tokens and USD (an estimate) with its `share` of the period's cost and its `confidence`, the general `action`, and up to three `targets` with the ready `steps` where the client documents the syntax (Claude Code: `disable-model-invocation` for a skill, the project scope `.mcp.json` for an MCP server). `more` counts the targets not listed, `below_threshold` the findings with a smaller saving. Computed, no model involved; `limit` (default 5) caps the tips. With `changed_at` (a date) it checks whether a change paid off instead: `checks` holds the tips of the window before the date, each with the saving per 1,000 requests before and after (`before_per_1k`, `after_per_1k`), `change_pct`, a `verdict` (`improved`, `unchanged`, `worse`, `too-little-data`) and the status of its targets (`resolved`, `open`, `unknown`); `new` lists tips that appeared after the date. `since` is ignored then. The fields are explained in the resource agentlens://glossary.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn tips(&self, Parameters(q): Parameters<TipsQuery>) -> CallToolResult {
        let f = q.query.filters();
        let limit = q
            .limit
            .unwrap_or(agentlens_core::analyzers::tips::DEFAULT_LIMIT);
        match q.changed_at {
            Some(changed_at) => {
                self.run(move |c| api::tips_check(c, &f, &changed_at, limit))
                    .await
            }
            None => self.run(move |c| api::tips(c, &f, limit)).await,
        }
    }

    #[tool(
        description = "Static context the clients add to every request: tool listings and definitions, MCP instructions, instruction files, agent and skill listings, with tokens and the overhead over the requests that followed. `tokens` and `overhead_tokens` of the rows are objects with a `measured` flag; `first_request` values were measured by the client.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn context(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::context(c, &f)).await
    }

    #[tool(
        description = "Installed skills, agents and MCP servers with their use count and the tokens they cost while idle (`overhead_tokens`, with a `measured` flag). Items with `uses` = 0 and `carried` = false were not used in the period (default 30 days); `carried` = true is a skill loaded before the period that a request in it still had in its context: do not call it unused.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn unused(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::unused(c, &f)).await
    }

    #[tool(
        description = "How sessions unfold: context growth with compactions, tool errors and retry loops, hooks and permission waits, and the call graph: which agent or skill (role) started which over the period, with runs, sessions, requests, tokens and cost per edge; `linked: false` marks runs whose caller is unknown. A period counts the requests and events made in it; a growth row with `ended_in_period` = false reaches beyond it, and its context sizes, near limit and files are those of the whole session.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn flow(&self, Parameters(q): Parameters<RoleQuery>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::flow(c, &f)).await
    }

    #[tool(
        description = "What does my current session cost: the figures so far of one session, by default the most recently active one of the directory the server runs in (it ran there or above it, up to the root of the git working tree; activity in the last 24 hours). Pass `session` with the id when several sessions run in one directory, else the answer can be that of another one. `data` is null without a session, else the session with its tokens (`input`, `output`, `cache_read`, `cache_write`), `measured_usd` (reported by the client) and `estimated_usd` (tokens times a price table), `unpriced_requests` (not in the cost; all `requests` unpriced: the cost is unknown, not zero), `context_tokens`, `context_window` and `context_share` (null when unknown) and `running_subagents`.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn status(&self, Parameters(q): Parameters<StatusQuery>) -> CallToolResult {
        let f = Filters {
            sources: q
                .source
                .into_iter()
                .filter(|s| !s.trim().is_empty())
                .collect(),
            session: q.session.into_iter().collect(),
            ..Filters::default()
        };
        let directory = q.directory.filter(|d| !d.trim().is_empty());
        self.run(move |c| {
            let directory = match directory {
                Some(d) => d.into(),
                // A session that is named needs no directory.
                None if f.session.iter().any(|s| !s.trim().is_empty()) => Default::default(),
                None => std::env::current_dir()
                    .map_err(|e| format!("cannot read the current directory: {e}"))?,
            };
            api::status(c, &f, &directory)
        })
        .await
    }

    #[tool(
        description = "What the usage costs in USD, grouped by model, project, branch, issue, session (one row per session in `report.sessions`, with peak context and the subagent share of the cost) or day (`by: \"day\"`: one row per day of the zone `tz`, oldest first, days without requests as zeros, a `(no date)` row last for requests of sessions without any time; `report.undated` counts the requests without a timestamp), split into measured (`measured_usd`, reported by the client) and estimated (`estimated_usd`, tokens times a price table) cost, optionally compared with another model. A computed cost that used the price of another version of the model is named in `priced_as_models` (model, key and requests) and in `priced_as` of the rows, the total and the sessions. A period counts the requests made in it. A session with `ended_in_period` = false reaches beyond the period: its duration, peak context, commits, pull requests and cost per result are those of the whole session, not of the period. Commits and pull requests of the groupings by project, branch and issue are those of the sessions that end in the period; model and day have none.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn cost(&self, Parameters(q): Parameters<CostQuery>) -> CallToolResult {
        let f = q.query.filters_with_roles(&q.role);
        let by = q.by.unwrap_or_else(|| "model".into());
        let what_if = q.what_if;
        let without = q.without;
        self.run(move |c| api::cost(c, &f, &by, what_if.as_deref(), &without))
            .await
    }

    #[tool(
        description = "How much of each budget of the user's `budgets.json` the current day, week or month has used, and so how much is left: per budget `amount_usd`, the window `since` and `until`, `measured_usd` (reported by the client) and `estimated_usd` (tokens times a price table), and `used_percent`. `state` is `ok` (below `warn_at_percent`), `warning` (at or above it, below the amount), `exceeded` (at or above the amount) or `unknown` (the window has requests and none has a price: the cost is not known, not zero). `projected_usd` is the cost at the end of the window if it goes on as so far, always an estimate, null when the cost is unknown or less than 5 % of the window has passed. `unpriced_requests` and `unpriced_models` (model and requests) are requests without a price: they are not in the cost, so the real use is higher. `premium_requests` and `ai_credits` are units of their own and not part of the cost. The cost is a list price, not the bill of a subscription. No budget: an empty list.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn budget(&self, Parameters(q): Parameters<BudgetQuery>) -> CallToolResult {
        self.run(move |c| api::budget(c, q.tz.as_deref())).await
    }

    #[tool(
        description = "What the sessions used in memory and CPU, from the resource samples poimen writes: per session, project, branch or issue (`by`) the `peak_memory` (`bytes`, `kind` pss, rss or mixed, `measured`), the `cpu_time` (`millis`, always an estimate) and the `samples` behind them, and in `commands` the programs with the highest peak memory (`top`, default 25, 0: all), by name only and never with arguments. A null value means no data, not zero; `sessions_with_data` and `sessions_without_data` say how many sessions have samples (0 with data: no resource data was found). `notes` say what the values cannot show. A period counts the samples taken in it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn resources(&self, Parameters(q): Parameters<ResourcesQuery>) -> CallToolResult {
        let f = q.query.filters();
        let by = q.by.unwrap_or_else(|| "session".into());
        let top = q.top.unwrap_or(DEFAULT_TOP);
        self.run(move |c| api::resources(c, &f, &by, top)).await
    }

    #[tool(
        description = "Prompt cache hit rate per session, project or source, and the share of requests that subagents made. A period counts the requests made in it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn efficiency(&self, Parameters(q): Parameters<EfficiencyQuery>) -> CallToolResult {
        let f = q.query.filters_with_roles(&q.role);
        let by = q.by.unwrap_or_else(|| "session".into());
        self.run(move |c| api::efficiency(c, &f, &by)).await
    }

    #[tool(
        description = "The coding agents side by side over the same sessions: requests, tokens, cache hit rate, tool errors, skills and time. A value a client does not record is null; `skill_overhead_tokens` has a `measured` flag. A period counts the requests and events made in it; session times are those of the sessions that end in it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn compare(&self, Parameters(q): Parameters<RoleQuery>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::compare(c, &f)).await
    }

    #[tool(
        description = "What changed: the period (`since`/`until`, default the last 30 days) next to a comparison window (`against` as `SINCE..UNTIL`, default the window of the same length right before), with `before`, `after`, `change` and `change_pct` for sessions, requests, tokens, USD (measured and estimated apart), cache hit rate, subagent share, tool errors and, per skill, loads and overhead tokens. A change is null when a window has no sessions; when the windows differ in length (`windows.normalized`) counts are per day. A change of an estimate has `measured: false`.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn trend(&self, Parameters(q): Parameters<TrendQuery>) -> CallToolResult {
        let f = q.query.filters();
        let against = match q
            .against
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
        {
            Some(a) => match f
                .zone("tz")
                .and_then(|z| api::parse_against(a, "against", &z.tz))
            {
                Ok(w) => Some(w),
                Err(e) => return failure(e),
            },
            None => None,
        };
        self.run(move |c| api::trend(c, &f, against)).await
    }

    #[tool(
        description = "The sessions in the period with source, id, project, model, start and end, so that one can be opened with the timeline tool. A period lists the sessions with something in it: `requests` is that of the period, the rest is of the whole session, and `ended_in_period` says whether it ends in it.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn sessions(&self, Parameters(q): Parameters<Query>) -> CallToolResult {
        let f = q.filters();
        self.run(move |c| api::sessions(c, &f)).await
    }

    #[tool(
        description = "The context size of every request of one session, with compactions and the events around them.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn timeline(&self, Parameters(q): Parameters<TimelineQuery>) -> CallToolResult {
        let f = q.query.filters();
        let (source, id) = (q.source, q.id);
        self.run(move |c| api::timeline(c, &f, &source, &id)).await
    }

    #[tool(
        description = "The call tree of one session: the main agent, every agent run under the run that started it and forked skills named by their skill, each with its own requests, tokens and cost. A run whose caller is unknown hangs under the main agent with linked false. Under each agent, detail nodes in order: skill-load (name, trigger, tokens_estimated), compaction and tool-calls (name, count, failed, duration_ms) for consecutive calls of one tool; they carry no requests or cost. thinned_from says how many nodes a long tree had before it was thinned.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn call_tree(&self, Parameters(q): Parameters<TimelineQuery>) -> CallToolResult {
        let f = q.query.filters();
        let (source, id) = (q.source, q.id);
        self.run(move |c| api::call_tree(c, &f, &source, &id)).await
    }
}

#[prompt_router]
impl AgentLensServer {
    #[prompt(
        name = "tips",
        description = "The few changes that save the most, in plain language, with the edits to make. Uses the tips tool first, then advice, skills, context or timeline where a tip is surprising. Changes nothing."
    )]
    async fn tips_prompt(
        &self,
        Parameters(args): Parameters<TipsPrompt>,
    ) -> Result<GetPromptResult, ErrorData> {
        let since = args.since.as_deref().unwrap_or("30d");
        let text = format!(
            "Tell me which few changes would save the most tokens and cost, with the agentlens tools. Look at the last {since} (pass it as `since`).\n\n\
1. Call `tips`. Its tips are computed from the numbers, not guessed, and come ranked by what each could have saved in the period (`headline`, `saving_usd`, `share` of the period's cost, `confidence`). Explain each tip in plain language, in that order.\n\
2. If a field is unclear, read the resource {GLOSSARY_URI} instead of guessing.\n\
3. Where a tip is surprising, look closer: `advice` for the whole finding, `skills` for one skill, `context` for what the clients add to every request, `timeline` for one long session.\n\
4. Propose the edits. For a target with `steps`, give the `file` and the `change` as they are; where a target has no step, use the tip's `action` and say that the syntax was not checked. `more` counts targets that are not listed, `below_threshold` findings that save less than the `threshold`.\n\n\
5. To see whether a change I made paid off, call `tips` again with `changed_at` set to the date of the change. Each tip of the window before it comes back with `before_per_1k` and `after_per_1k` (the saving per 1,000 requests), `change_pct`, a `verdict` (`improved`, `unchanged`, `worse`, or `too-little-data` when a window has fewer than 50 requests) and its targets as `resolved`, `open` or `unknown` (not listed, but the finding's items are cut). `new` lists tips that appeared after the date; they have no verdict. Say plainly what worked and what is still open.\n\n\
Rules for the conclusions:\n\
- Trust a number without a tilde (`measured: true`); say so when a conclusion rests on an estimate (`~`, `measured: false`). A saving in USD is always an estimate.\n\
- `confidence` says how sure a saving is: `measured`, `estimated`, or `inferred`. An `inferred` saving rests on an assumption; say so.\n\
- Do not change anything yourself. List the changes, with the saving each would bring, and let me decide."
        );
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                .with_description("The changes that save the most, with the edits to make"),
        )
    }

    #[prompt(
        name = "optimize-skills",
        description = "Analyze how the coding agents use skills and what that costs in tokens, and propose concrete changes. Uses the advice tool first, then the others where something needs a closer look."
    )]
    async fn optimize_skills(
        &self,
        Parameters(args): Parameters<OptimizeSkills>,
    ) -> Result<GetPromptResult, ErrorData> {
        let since = args.since.as_deref().unwrap_or("30d");
        let text = format!(
            "Analyze how my coding agents use skills and what that costs in tokens, with the agentlens tools, and propose concrete changes. Look at the last {since} (pass it as `since`).\n\n\
1. Call `advice` first. Its findings are computed from the numbers, not guessed, and come ranked by what each could have saved in the period (`rank`, `impact.saving`, `impact.saving_usd`, an estimate from the price table): explain them in plain language in that order. The advice covers working habits too (a large context, retry loops after failing tool calls), not only skills.\n\
2. If a field is unclear (load, carry, baseline, follow-on, file uses, overhead), read the resource {GLOSSARY_URI} instead of guessing.\n\
3. Look closer at anything surprising with the other tools: `skills` for one skill, `unused` for agents and MCP servers, `context` for instruction files and tool definitions, `sessions` and `timeline` for a long session, `trend` for what changed against the period before (cost, tokens, cache hit rate, skill overhead).\n\
4. For the top findings about skills, agents and MCP servers, call `cost` with `without` (a list of `skill:NAME`, `agent:NAME`, `mcp-server:NAME`) to see the tokens and cost the listing of the item added to the requests of the period. The result is an estimate: say so, and do not promise it as a saving.\n\n\
Rules for the conclusions:\n\
- Trust a number without a tilde (`measured: true`); say so when a conclusion rests on an estimate (`~`, `measured: false`).\n\
- `impact.confidence` says how sure a saving is: `measured`, `estimated`, or `inferred`. An `inferred` saving rests on an assumption (for the context size: that the work could have run in a fresh session); say so.\n\
- A skill is only unused if `invocations`, `file_uses` and `carry.requests` are all 0 (`unused` also says `carried` for one loaded before the period and still in the context), and one that is needed rarely can still be worth keeping.\n\
- Follow-on is the activity after a skill, not cost the skill caused.\n\
- Do not change anything yourself. List the changes, with the saving each would bring, and let me decide."
        );
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                .with_description("Analyze skill use and token cost, and propose changes"),
        )
    }
}

#[tool_handler]
#[prompt_handler]
impl ServerHandler for AgentLensServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("agentlens", agentlens_core::VERSION))
        .with_instructions(
            "Read-only analyses of the token use of coding agents (Claude Code, OpenCode, Copilot CLI, VS Code Copilot) from the session files on this machine. Every number says whether the client measured it or AgentLens estimated it. The resource agentlens://glossary explains the field names; the prompt tips names the few changes that save the most, the prompt optimize-skills runs a complete analysis of the skill setup."
                .to_string(),
        )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new(GLOSSARY_URI, "glossary")
                .with_title("AgentLens glossary")
                .with_description(
                    "What the terms and fields mean: measured and estimated, load, carry, baseline, overhead, follow-on, file use, cache hit rate and more.",
                )
                .with_mime_type("text/markdown"),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != GLOSSARY_URI {
            return Err(ErrorData::resource_not_found(
                format!("there is no resource {}", request.uri),
                None,
            ));
        }
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(GLOSSARY, GLOSSARY_URI).with_mime_type("text/markdown"),
        ])
        .into())
    }
}
