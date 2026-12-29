//! The CSV of each analysis: the columns and the formatting of `--format csv`. The CLI prints the
//! result and the application saves it, so both produce the same file.
//!
//! Counts are plain integers, money and rates have six decimals, an unknown value is an empty
//! cell. Measured and estimated values are separate columns where a report distinguishes them.

use std::fmt;
use std::path::PathBuf;

use crate::analyzers::advice::AdviceReport;
use crate::analyzers::budget::BudgetReport;
use crate::analyzers::compare::SourceStats;
use crate::analyzers::context::ContextRow;
use crate::analyzers::cost::{CostRow, SessionCost, WhatIfReport};
use crate::analyzers::cost_without::WithoutReport;
use crate::analyzers::efficiency::{CacheRow, RoleRow};
use crate::analyzers::flow::{HookStats, SessionGrowth, ToolErrors};
use crate::analyzers::resources::{CommandRow, PeakMemory, ResourceRow};
use crate::analyzers::skills::SkillStats;
use crate::analyzers::tips::{TipCheck, TipsReport};
use crate::analyzers::trend::TrendReport;
use crate::analyzers::unused::{UnusedItem, UnusedKind};
use crate::model::{ContextKind, CpuTime};

/// Writing the CSV failed (only an I/O or encoding problem of the writer).
#[derive(Debug)]
pub struct CsvError(String);

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot write the CSV: {}", self.0)
    }
}

impl std::error::Error for CsvError {}

/// A header and rows as CSV text.
pub fn write(header: &[&str], rows: Vec<Vec<String>>) -> Result<String, CsvError> {
    let err = |e: &dyn fmt::Display| CsvError(e.to_string());
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(header).map_err(|e| err(&e))?;
    for row in rows {
        w.write_record(row).map_err(|e| err(&e))?;
    }
    let bytes = w.into_inner().map_err(|e| err(&e))?;
    String::from_utf8(bytes).map_err(|e| err(&e))
}

fn project(p: &Option<PathBuf>) -> String {
    p.as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "-".into())
}

fn kind_id(kind: ContextKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn unused_kind(k: UnusedKind) -> &'static str {
    match k {
        UnusedKind::Skill => "skill",
        UnusedKind::Agent => "agent",
        UnusedKind::McpServer => "mcp-server",
    }
}

fn attributed_tokens(s: &SkillStats) -> u64 {
    let a = &s.attributed;
    a.input + a.output + a.cache_read + a.cache_write
}

/// `skills`: one row per skill, in the order given.
pub fn skills(skills: &[&SkillStats]) -> Result<String, CsvError> {
    let header = [
        "skill",
        "in_inventory",
        "uses",
        "sessions",
        "load_tokens",
        "load_measured",
        "carry_tokens",
        "baseline_tokens",
        "overhead_tokens",
        "follow_on_requests",
        "follow_on_input",
        "follow_on_output",
        "attributed_requests",
        "attributed_tokens",
        "baseline_measured",
        "carry_measured",
        "overhead_measured",
        "file_uses",
    ];
    let rows = skills
        .iter()
        .map(|s| {
            vec![
                s.name.clone(),
                s.in_inventory.to_string(),
                s.invocations.to_string(),
                s.sessions.to_string(),
                s.load.count.to_string(),
                s.load.measured.to_string(),
                s.carry.tokens.count.to_string(),
                s.baseline.tokens.count.to_string(),
                s.overhead_tokens().to_string(),
                s.follow_on.requests.to_string(),
                (s.follow_on.input + s.follow_on.cache_read + s.follow_on.cache_write).to_string(),
                s.follow_on.output.to_string(),
                s.attributed.requests.to_string(),
                attributed_tokens(s).to_string(),
                s.baseline.tokens.measured.to_string(),
                s.carry.tokens.measured.to_string(),
                (s.baseline.tokens.measured && s.load.measured && s.carry.tokens.measured)
                    .to_string(),
                s.file_uses.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// The cells of a peak: bytes, kind and measured, all empty without data.
fn peak_cells(peak: Option<PeakMemory>) -> [String; 3] {
    peak.map(|p| {
        [
            p.bytes.to_string(),
            p.kind.id().to_owned(),
            p.measured.to_string(),
        ]
    })
    .unwrap_or_default()
}

fn cpu_cells(cpu: Option<CpuTime>) -> [String; 2] {
    cpu.map(|c| [c.millis.to_string(), c.measured.to_string()])
        .unwrap_or_default()
}

/// `resources`: one row per group.
pub fn resources(rows: &[&ResourceRow]) -> Result<String, CsvError> {
    let header = [
        "key",
        "sessions",
        "sessions_with_data",
        "peak_memory_bytes",
        "peak_memory_kind",
        "peak_memory_measured",
        "cpu_time_ms",
        "cpu_time_measured",
        "samples",
        "first_sample",
        "last_sample",
        "samples_measured",
    ];
    let body = rows
        .iter()
        .map(|r| {
            let samples: [String; 4] = r
                .samples
                .map(|s| {
                    [
                        s.count.to_string(),
                        s.from.to_string(),
                        s.to.to_string(),
                        s.measured.to_string(),
                    ]
                })
                .unwrap_or_default();
            let mut cells = vec![
                r.key.clone(),
                r.sessions.to_string(),
                r.sessions_with_data.to_string(),
            ];
            cells.extend(peak_cells(r.peak_memory));
            cells.extend(cpu_cells(r.cpu_time));
            cells.extend(samples);
            cells
        })
        .collect();
    write(&header, body)
}

/// `resources`, the command table: one row per command.
pub fn resource_commands(rows: &[&CommandRow]) -> Result<String, CsvError> {
    let header = [
        "command",
        "sessions",
        "peak_memory_bytes",
        "peak_memory_kind",
        "peak_memory_measured",
        "cpu_time_ms",
        "cpu_time_measured",
    ];
    let body = rows
        .iter()
        .map(|r| {
            let mut cells = vec![r.command.clone(), r.sessions.to_string()];
            cells.extend(peak_cells(Some(r.peak_memory)));
            cells.extend(cpu_cells(Some(r.cpu_time)));
            cells
        })
        .collect();
    write(&header, body)
}

/// `context`: one row per source, project, kind and owner.
pub fn context(rows: &[&ContextRow]) -> Result<String, CsvError> {
    let header = [
        "source",
        "project",
        "kind",
        "owner",
        "items",
        "bytes",
        "tokens",
        "requests",
        "overhead_tokens",
        "tokens_measured",
    ];
    let body = rows
        .iter()
        .map(|r| {
            vec![
                r.source.id().to_owned(),
                project(&r.project),
                kind_id(r.kind),
                r.owner.clone(),
                r.items.to_string(),
                r.bytes.to_string(),
                r.tokens.count.to_string(),
                r.requests.to_string(),
                r.overhead_tokens.count.to_string(),
                r.tokens.measured.to_string(),
            ]
        })
        .collect();
    write(&header, body)
}

/// `unused`: one row per skill, agent or MCP server.
pub fn unused(items: &[&UnusedItem]) -> Result<String, CsvError> {
    let header = [
        "kind",
        "name",
        "project",
        "clients",
        "uses",
        "requests",
        "overhead_tokens",
        "overhead_measured",
        "carried",
    ];
    let rows = items
        .iter()
        .map(|i| {
            vec![
                unused_kind(i.kind).to_owned(),
                i.name.clone(),
                project(&i.project),
                i.clients
                    .iter()
                    .map(|c| c.id())
                    .collect::<Vec<_>>()
                    .join(" "),
                i.uses.to_string(),
                i.requests.to_string(),
                i.overhead_tokens
                    .map(|t| t.count.to_string())
                    .unwrap_or_default(),
                i.overhead_tokens
                    .map(|t| t.measured.to_string())
                    .unwrap_or_default(),
                i.carried.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `compare`: one row per source; a value the client does not record is an empty cell.
pub fn compare(sources: &[SourceStats]) -> Result<String, CsvError> {
    let header = [
        "source",
        "sessions",
        "requests",
        "input_tokens",
        "output_tokens",
        "cache_hit_rate",
        "tool_calls",
        "tool_errors",
        "tool_error_rate",
        "skill_invocations",
        "skill_overhead_tokens",
        "total_duration_ms",
        "mean_session_ms",
        "skill_overhead_measured",
    ];
    let opt = |v: Option<String>| v.unwrap_or_default();
    let rows = sources
        .iter()
        .map(|s| {
            vec![
                s.source.id().to_owned(),
                s.sessions.to_string(),
                opt(s.requests.map(|v| v.to_string())),
                opt(s.input_tokens.map(|v| v.to_string())),
                opt(s.output_tokens.map(|v| v.to_string())),
                opt(s.cache_hit_rate.map(|v| format!("{v:.6}"))),
                s.tool_calls.to_string(),
                s.tool_errors.to_string(),
                opt(s.tool_error_rate.map(|v| format!("{v:.6}"))),
                s.skill_invocations.to_string(),
                opt(s.skill_overhead_tokens.map(|v| v.count.to_string())),
                opt(s.total_duration_ms.map(|v| v.to_string())),
                opt(s.mean_session_ms.map(|v| v.to_string())),
                opt(s.skill_overhead_tokens.map(|v| v.measured.to_string())),
            ]
        })
        .collect();
    write(&header, rows)
}

/// AI credits: an empty field when the client recorded none, never 0.
fn credits(v: f64) -> String {
    if v > 0.0 {
        format!("{v:.6}")
    } else {
        String::new()
    }
}

/// `cost`: one row per group; `label` names the first column (`model`, `project`, ...). Every
/// grouping but `model` and `day` has the commits, pull requests and the cost per result; an unknown value is
/// an empty field, never 0.
pub fn cost(rows: &[CostRow], label: &str) -> Result<String, CsvError> {
    let with_outcome = !matches!(label, "model" | "day");
    let mut header = vec![
        label,
        "requests",
        "input_tokens",
        "output_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "measured_usd",
        "estimated_usd",
        "unpriced_requests",
        "premium_requests",
        "ai_credits",
    ];
    if with_outcome {
        header.extend([
            "commits",
            "pull_requests",
            "outcome_measured",
            "usd_per_commit",
            "usd_per_pull_request",
            "outcome_cost_estimated",
        ]);
    }
    let body = rows
        .iter()
        .map(|x| {
            let mut cells = vec![
                x.key.clone(),
                x.requests.to_string(),
                x.input.to_string(),
                x.output.to_string(),
                x.cache_read.to_string(),
                x.cache_write.to_string(),
                format!("{:.6}", x.measured_usd),
                format!("{:.6}", x.estimated_usd),
                x.unpriced_requests.to_string(),
                x.premium_requests.to_string(),
                credits(x.ai_credits),
            ];
            if with_outcome {
                cells.extend([
                    x.commits.map(|v| v.to_string()).unwrap_or_default(),
                    x.pull_requests.map(|v| v.to_string()).unwrap_or_default(),
                    x.outcome_measured
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    x.usd_per_commit
                        .map(|v| format!("{v:.6}"))
                        .unwrap_or_default(),
                    x.usd_per_pull_request
                        .map(|v| format!("{v:.6}"))
                        .unwrap_or_default(),
                    x.usd_per_commit
                        .or(x.usd_per_pull_request)
                        .map(|_| x.outcome_cost_estimated.to_string())
                        .unwrap_or_default(),
                ]);
            }
            cells
        })
        .collect();
    write(&header, body)
}

/// `budget`: one row per budget, in the order of the file. A missing value is an empty field, never 0:
/// also the cost when no request of the window has a price. `unpriced_models` lists `MODEL=REQUESTS`.
pub fn budget(report: &BudgetReport) -> Result<String, CsvError> {
    let header = [
        "name",
        "per",
        "amount_usd",
        "source",
        "project",
        "warn_at_percent",
        "since",
        "until",
        "requests",
        "measured_usd",
        "estimated_usd",
        "used_percent",
        "projected_usd",
        "state",
        "unpriced_requests",
        "unpriced_models",
        "premium_requests",
        "ai_credits",
    ];
    let body = report
        .budgets
        .iter()
        .map(|b| {
            let number = |v: Option<f64>| v.map(|v| format!("{v:.6}")).unwrap_or_default();
            let known = |v: f64| number(b.cost_known().then_some(v));
            let unpriced: Vec<String> = b
                .unpriced_models
                .iter()
                .map(|(model, requests)| format!("{model}={requests}"))
                .collect();
            vec![
                b.name.clone(),
                b.per.id().to_owned(),
                format!("{:.6}", b.amount_usd),
                b.source.map(|s| s.id().to_owned()).unwrap_or_default(),
                b.project
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                b.warn_at_percent.to_string(),
                b.since.to_string(),
                b.until.to_string(),
                b.requests.to_string(),
                known(b.measured_usd),
                known(b.estimated_usd),
                number(b.used_percent),
                number(b.projected_usd),
                b.state.id().to_owned(),
                b.unpriced_requests.to_string(),
                unpriced.join(";"),
                b.premium_requests.to_string(),
                credits(b.ai_credits),
            ]
        })
        .collect();
    write(&header, body)
}

/// `cost --by session`: one row per session; an unknown cost, and the commits and pull requests of a
/// source that does not record them, are empty fields, never 0. A session that does not end in the
/// period (`ended_in_period`) also has no duration, peak context or results: they are not of the period.
pub fn session_cost(rows: &[SessionCost]) -> Result<String, CsvError> {
    let header = [
        "session",
        "source",
        "project",
        "started_at",
        "duration_ms",
        "issue",
        "models",
        "requests",
        "main_requests",
        "peak_context_tokens",
        "input_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "output_tokens",
        "measured_usd",
        "estimated_usd",
        "unpriced_requests",
        "subagent_usd",
        "subagent_share",
        "ai_credits",
        "commits",
        "pull_requests",
        "outcome_measured",
        "usd_per_commit",
        "usd_per_pull_request",
        "outcome_cost_estimated",
        "ended_in_period",
    ];
    let body = rows
        .iter()
        .map(|s| {
            let known = s.cost_known();
            // Session-level figures belong to the period in which the session ends.
            let whole = |v: Option<String>| v.filter(|_| s.ended_in_period).unwrap_or_default();
            let usd = |v: f64| {
                if known {
                    format!("{v:.6}")
                } else {
                    String::new()
                }
            };
            vec![
                s.session.clone(),
                s.source.id().to_owned(),
                s.project
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                s.started_at.map(|t| t.to_string()).unwrap_or_default(),
                whole(s.duration_ms.map(|v| v.to_string())),
                s.issue.clone().unwrap_or_default(),
                s.models.join(";"),
                s.requests.to_string(),
                s.main_requests.to_string(),
                whole(Some(s.peak_context.to_string())),
                s.input.to_string(),
                s.cache_read.to_string(),
                s.cache_write.to_string(),
                s.output.to_string(),
                usd(s.measured_usd),
                usd(s.estimated_usd),
                s.unpriced_requests.to_string(),
                usd(s.subagent_usd),
                s.subagent_share()
                    .map(|v| format!("{v:.4}"))
                    .unwrap_or_default(),
                credits(s.ai_credits),
                whole(s.commits.map(|v| v.to_string())),
                whole(s.pull_requests.map(|v| v.to_string())),
                // Empty for a source that records neither: no data, not "estimated".
                whole(s.commits.map(|_| s.outcome_measured.to_string())),
                whole(s.usd_per_commit.map(|v| format!("{v:.6}"))),
                whole(s.usd_per_pull_request.map(|v| format!("{v:.6}"))),
                whole(
                    s.usd_per_commit
                        .or(s.usd_per_pull_request)
                        .map(|_| s.outcome_cost_estimated.to_string()),
                ),
                s.ended_in_period.to_string(),
            ]
        })
        .collect();
    write(&header, body)
}

/// `cost --what-if`: the actual and the what-if price per model.
pub fn what_if(w: &WhatIfReport) -> Result<String, CsvError> {
    let header = [
        "model",
        "requests",
        "actual_usd",
        "what_if_usd",
        "excluded_requests",
    ];
    let rows = w
        .rows
        .iter()
        .map(|x| {
            vec![
                x.model.clone(),
                x.requests.to_string(),
                format!("{:.6}", x.actual_usd),
                format!("{:.6}", x.what_if_usd),
                x.excluded_requests.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `cost --without`: the estimated tokens and cost per removed item.
pub fn without(w: &WithoutReport) -> Result<String, CsvError> {
    let header = [
        "item",
        "kind",
        "installations",
        "requests",
        "estimated_tokens",
        "estimated_usd",
        "unpriced_requests",
    ];
    let rows = w
        .rows
        .iter()
        .map(|x| {
            vec![
                x.item.clone(),
                serde_json::to_value(x.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                x.installations.to_string(),
                x.requests.to_string(),
                x.tokens.count.to_string(),
                format!("{:.6}", x.cost_usd),
                x.unpriced_requests.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `efficiency`: the cache table.
pub fn cache(rows: &[CacheRow]) -> Result<String, CsvError> {
    let header = [
        "key",
        "source",
        "requests",
        "input_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "hit_rate",
    ];
    let body = rows
        .iter()
        .map(|r| {
            vec![
                r.key.clone(),
                r.source.id().to_owned(),
                r.requests.to_string(),
                r.input.to_string(),
                r.cache_read.to_string(),
                r.cache_write.to_string(),
                r.hit_rate.map(|h| format!("{h:.6}")).unwrap_or_default(),
            ]
        })
        .collect();
    write(&header, body)
}

/// `efficiency --section roles`: the roles table. An empty cell is missing data.
pub fn roles(rows: &[RoleRow]) -> Result<String, CsvError> {
    let header = [
        "role",
        "kind",
        "runs",
        "requests",
        "requests_per_run",
        "input_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "output_tokens",
        "usd",
        "usd_per_run",
        "cost_measured",
        "unpriced_requests",
        "models",
        "first_request_context",
        "uncached_after_first",
        "tokens_measured",
        "hit_rate",
    ];
    let usd = |v: Option<f64>| v.map(|v| format!("{v:.6}")).unwrap_or_default();
    let body = rows
        .iter()
        .map(|r| {
            vec![
                r.role.clone(),
                serde_json::to_value(r.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                r.runs.to_string(),
                r.requests.to_string(),
                format!("{:.2}", r.requests_per_run),
                r.input.to_string(),
                r.cache_read.to_string(),
                r.cache_write.to_string(),
                r.output.to_string(),
                usd(r.usd),
                usd(r.usd_per_run),
                r.cost_measured.to_string(),
                r.unpriced_requests.to_string(),
                r.models.join(";"),
                // No first request in the period: empty, not 0.
                Some(r.first_request_context)
                    .filter(|c| c.count > 0 || c.measured)
                    .map(|c| c.count.to_string())
                    .unwrap_or_default(),
                r.uncached_after_first.count.to_string(),
                r.first_request_context.measured.to_string(),
                r.hit_rate.map(|h| format!("{h:.6}")).unwrap_or_default(),
            ]
        })
        .collect();
    write(&header, body)
}

/// `flow --section calls`: one row per edge. Costs are empty without a price.
pub fn calls(edges: &[crate::analyzers::calls::CallEdge]) -> Result<String, CsvError> {
    let header = [
        "from",
        "to",
        "linked",
        "runs",
        "sessions",
        "requests",
        "input_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "output_tokens",
        "tokens_measured",
        "usd_measured",
        "usd_estimated",
        "unpriced_requests",
    ];
    let rows = edges
        .iter()
        .map(|e| {
            vec![
                e.from.clone(),
                e.to.clone(),
                e.linked.to_string(),
                e.runs.to_string(),
                e.sessions.to_string(),
                e.requests.to_string(),
                e.input.to_string(),
                e.cache_read.to_string(),
                e.cache_write.to_string(),
                e.output.to_string(),
                e.measured.to_string(),
                format!("{:.6}", e.usd_measured),
                format!("{:.6}", e.usd_estimated),
                e.unpriced_requests.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `flow --section hooks`.
pub fn hooks(hooks: &[HookStats]) -> Result<String, CsvError> {
    let header = [
        "source",
        "hook",
        "runs",
        "failures",
        "no_outcome",
        "total_ms",
    ];
    let rows = hooks
        .iter()
        .map(|h| {
            vec![
                h.source.id().to_owned(),
                h.hook.clone(),
                h.runs.to_string(),
                h.failures.to_string(),
                h.unknown.to_string(),
                h.total_ms.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `flow --section growth`. A session that does not end in the period (`ended_in_period`) has no
/// context sizes, near-limit mark or files: they are not of the period.
pub fn growth(growth: &[SessionGrowth]) -> Result<String, CsvError> {
    let header = [
        "source",
        "session",
        "project",
        "model",
        "requests",
        "first_tokens",
        "last_tokens",
        "peak_tokens",
        "compactions",
        "compaction_tokens",
        "near_limit",
        "files_written",
        "files_read",
        "files_measured",
        "ended_in_period",
    ];
    let rows = growth
        .iter()
        .map(|g| {
            let whole = |v: Option<String>| v.filter(|_| g.ended_in_period).unwrap_or_default();
            vec![
                g.source.id().to_owned(),
                g.session.clone(),
                project(&g.project),
                g.model.clone().unwrap_or_default(),
                g.requests.to_string(),
                whole(Some(g.first_tokens.to_string())),
                whole(Some(g.last_tokens.to_string())),
                whole(Some(g.peak_tokens.to_string())),
                g.compactions.len().to_string(),
                g.compactions
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
                whole(Some(g.near_limit.to_string())),
                // Empty for a source that does not record files: no data, not 0.
                whole(g.files_written.map(|v| v.to_string())),
                whole(g.files_read.map(|v| v.to_string())),
                whole(g.files_written.map(|_| g.files_measured.to_string())),
                g.ended_in_period.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `flow --section errors`.
pub fn errors(tools: &[ToolErrors]) -> Result<String, CsvError> {
    let header = [
        "source",
        "tool",
        "calls",
        "errors",
        "unknown",
        "retry_loops",
    ];
    let rows = tools
        .iter()
        .map(|t| {
            vec![
                t.source.id().to_owned(),
                t.tool.clone(),
                t.calls.to_string(),
                t.errors.to_string(),
                t.unknown.to_string(),
                t.loops.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

/// `advise`: one row per skill of each finding, with the finding's rank and saving on every row.
pub fn advice(report: &AdviceReport) -> Result<String, CsvError> {
    let header = [
        "finding",
        "skill",
        "tokens",
        "tokens_measured",
        "requests",
        "detail",
        "rank",
        "saving_tokens",
        "saving_usd",
        "confidence",
    ];
    let id = |v: serde_json::Result<serde_json::Value>| {
        v.ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    for f in &report.findings {
        let kind = id(serde_json::to_value(f.kind));
        let confidence = id(serde_json::to_value(f.impact.confidence));
        let usd = f
            .impact
            .saving_usd
            .map(|u| format!("{u:.6}"))
            .unwrap_or_default();
        for i in &f.items {
            rows.push(vec![
                kind.clone(),
                i.name.clone(),
                i.tokens.count.to_string(),
                i.tokens.measured.to_string(),
                i.requests.to_string(),
                i.detail.clone(),
                f.rank.to_string(),
                f.impact.saving.count.to_string(),
                usd.clone(),
                confidence.clone(),
            ]);
        }
    }
    write(&header, rows)
}

/// `tips`: one row per target of each tip, with the tip's rank, kind and saving on every row and the
/// ready steps of the target (their changes, separated by `; `; empty where there is none).
pub fn tips(report: &TipsReport) -> Result<String, CsvError> {
    let header = [
        "rank",
        "kind",
        "target",
        "saving_tokens",
        "saving_usd",
        "confidence",
        "step",
    ];
    let id = |v: serde_json::Result<serde_json::Value>| {
        v.ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    for t in &report.tips {
        let usd = t.saving_usd.map(|u| format!("{u:.6}")).unwrap_or_default();
        for target in &t.targets {
            let step = target
                .steps
                .iter()
                .map(|s| s.change.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            rows.push(vec![
                t.rank.to_string(),
                id(serde_json::to_value(t.kind)),
                target.name.clone(),
                t.saving.count.to_string(),
                usd.clone(),
                id(serde_json::to_value(t.confidence)),
                step,
            ]);
        }
    }
    write(&header, rows)
}

/// `tips --changed-at`: one row per target of each checked tip, with the tip's rank, kind and verdict
/// on every row, the `unit` (`usd` or `tokens`), the saving per 1,000 requests before and after the date and its change in percent
/// (empty where a value is missing).
pub fn tips_check(report: &TipCheck) -> Result<String, CsvError> {
    let header = [
        "rank",
        "kind",
        "verdict",
        "target",
        "status",
        "unit",
        "before_per_1k",
        "after_per_1k",
        "change_pct",
    ];
    let id = |v: serde_json::Result<serde_json::Value>| {
        v.ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let number = |v: Option<f64>| v.map(|v| format!("{v:.6}")).unwrap_or_default();
    let mut rows = Vec::new();
    for c in &report.checks {
        for target in &c.targets {
            rows.push(vec![
                c.tip.rank.to_string(),
                id(serde_json::to_value(c.tip.kind)),
                id(serde_json::to_value(c.verdict)),
                target.name.clone(),
                id(serde_json::to_value(target.status)),
                id(serde_json::to_value(c.unit)),
                number(c.before_per_1k),
                number(c.after_per_1k),
                number(c.change_pct),
            ]);
        }
    }
    write(&header, rows)
}

/// `trend`: one row per figure (two per skill) with the value in the comparison window (`before`), in
/// the current one (`after`) and the change; a missing value is an empty cell. With `normalized`
/// windows the counts are per day.
pub fn trend(report: &TrendReport) -> Result<String, CsvError> {
    let header = [
        "group",
        "figure",
        "skill",
        "status",
        "before",
        "after",
        "change",
        "change_pct",
        "measured",
    ];
    let num = |v: Option<f64>| v.map(|v| format!("{v:.6}")).unwrap_or_default();
    let rows = report
        .figures()
        .iter()
        .map(|r| {
            vec![
                r.group.to_owned(),
                r.figure.to_owned(),
                r.skill.map(|s| s.name.clone()).unwrap_or_default(),
                r.skill
                    .map(|s| {
                        serde_json::to_value(s.status)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .unwrap_or_default()
                    })
                    .unwrap_or_default(),
                num(r.delta.before),
                num(r.delta.after),
                num(r.delta.change),
                num(r.delta.change_pct),
                r.delta.measured.to_string(),
            ]
        })
        .collect();
    write(&header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::resources::{PeakKind, SampleRange};

    #[test]
    fn a_missing_value_of_a_budget_is_an_empty_field_and_never_zero() {
        use crate::analyzers::budget::{BudgetState, BudgetUse};
        use crate::budgets::BudgetPer;
        use crate::model::Source;

        let known = BudgetUse {
            name: "webshop".into(),
            per: BudgetPer::Day,
            amount_usd: 10.0,
            source: Some(Source::ClaudeCode),
            project: Some("/work/webshop".into()),
            warn_at_percent: 70.0,
            since: "2026-10-02T00:00:00Z".parse().unwrap(),
            until: "2026-10-03T00:00:00Z".parse().unwrap(),
            requests: 4,
            measured_usd: 0.0,
            estimated_usd: 7.5,
            used_percent: Some(75.0),
            projected_usd: Some(15.0),
            state: BudgetState::Warning,
            unpriced_requests: 0,
            unpriced_models: Default::default(),
            premium_requests: 1.5,
            ai_credits: 2.0,
        };
        let unknown = BudgetUse {
            name: "day".into(),
            source: None,
            project: None,
            estimated_usd: 0.0,
            used_percent: None,
            projected_usd: None,
            state: BudgetState::Unknown,
            unpriced_requests: 4,
            unpriced_models: [("a".into(), 3), ("b".into(), 1)].into(),
            premium_requests: 0.0,
            ai_credits: 0.0,
            ..known.clone()
        };
        let text = budget(&BudgetReport {
            budgets: vec![known, unknown],
        })
        .unwrap();
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            [
                "name,per,amount_usd,source,project,warn_at_percent,since,until,requests,measured_usd,estimated_usd,used_percent,projected_usd,state,unpriced_requests,unpriced_models,premium_requests,ai_credits",
                "webshop,day,10.000000,claude-code,/work/webshop,70,2026-10-02T00:00:00Z,2026-10-03T00:00:00Z,4,0.000000,7.500000,75.000000,15.000000,warning,0,,1.5,2.000000",
                "day,day,10.000000,,,70,2026-10-02T00:00:00Z,2026-10-03T00:00:00Z,4,,,,,unknown,4,a=3;b=1,0,",
            ]
        );
    }

    #[test]
    fn resources_without_data_are_empty_cells_and_never_zero() {
        let at = "2026-10-01T10:00:00Z".parse().unwrap();
        let cpu = CpuTime {
            millis: 1500,
            measured: false,
        };
        let peak = PeakMemory {
            bytes: 2048,
            kind: PeakKind::Mixed,
            measured: true,
        };
        let with = ResourceRow {
            key: "a".into(),
            sessions: 1,
            sessions_with_data: 1,
            peak_memory: Some(peak),
            cpu_time: Some(cpu),
            samples: Some(SampleRange {
                count: 2,
                from: at,
                to: at,
                measured: true,
            }),
        };
        let without = ResourceRow {
            key: "b".into(),
            sessions: 1,
            sessions_with_data: 0,
            peak_memory: None,
            cpu_time: None,
            samples: None,
        };
        let text = resources(&[&with, &without]).unwrap();
        let lines: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "a,1,1,2048,mixed,true,1500,false,2,2026-10-01T10:00:00Z,2026-10-01T10:00:00Z,true",
                "b,1,0,,,,,,,,,",
            ]
        );

        let command = CommandRow {
            command: "demo-build".into(),
            peak_memory: peak,
            cpu_time: cpu,
            sessions: 3,
        };
        let text = resource_commands(&[&command]).unwrap();
        assert_eq!(
            text.lines().nth(1),
            Some("demo-build,3,2048,mixed,true,1500,false")
        );
    }
}
