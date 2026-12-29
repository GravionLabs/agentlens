use jiff::tz::TimeZone;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use agentlens_core::adapter::{Registry, SessionFilter};
use agentlens_core::analyzers::cost::{
    CostReport, CostRow, Grouping, NO_DATE, PricedAs, SessionCost, Undated, WhatIfReport,
};
use agentlens_core::analyzers::cost_without::{self, WithoutReport};
use agentlens_core::env::Env;
use agentlens_core::export;
use agentlens_core::model::Source;
use agentlens_core::pipeline::cost_run;
use agentlens_core::prices;
use anyhow::{Result, anyhow, bail};

use crate::output;

use crate::args::{CostBy, Format};

fn usd(v: f64) -> String {
    format!("${v:.2}")
}

/// `text` followed by the keys whose price stood in for another version, if any.
fn marked(text: String, priced_as: &BTreeMap<String, String>) -> String {
    if priced_as.is_empty() {
        return text;
    }
    let keys: BTreeSet<&str> = priced_as.values().map(String::as_str).collect();
    let keys: Vec<&str> = keys.into_iter().collect();
    format!("{text} (priced as {})", keys.join(", "))
}

/// `Priced as another version: <model> as <key> (<n> requests)`, if any.
fn print_priced_as(models: &BTreeMap<String, PricedAs>) {
    if models.is_empty() {
        return;
    }
    let list: Vec<String> = models
        .iter()
        .map(|(m, p)| {
            let plural = if p.requests == 1 { "" } else { "s" };
            format!(
                "{m} as {} ({} request{plural})",
                p.priced_as,
                output::number(p.requests)
            )
        })
        .collect();
    println!("Priced as another version: {}.", list.join(", "));
}

/// Where the requests without a timestamp went, if there are any.
fn print_undated(u: &Undated) {
    if u.requests_dated_by_session > 0 {
        println!(
            "Requests without a timestamp, counted on the day of their session: {}.",
            output::number(u.requests_dated_by_session)
        );
    }
    if u.requests_without_date > 0 {
        println!(
            "Requests of sessions without any time, in the `{NO_DATE}` row: {} (sessions: {}).",
            output::number(u.requests_without_date),
            output::number(u.sessions_without_time)
        );
    }
}

/// `$1.50`, `~$1.50` for computed values, `$1.50 + ~$2.00` for a mix, marked where a price of
/// another version was used.
fn money(r: &CostRow) -> String {
    marked(amount(r), &r.priced_as)
}

fn amount(r: &CostRow) -> String {
    match (r.measured_usd > 0.0, r.estimated_usd > 0.0) {
        (true, true) => format!("{} + ~{}", usd(r.measured_usd), usd(r.estimated_usd)),
        (false, true) => format!("~{}", usd(r.estimated_usd)),
        (true, false) => usd(r.measured_usd),
        (false, false) if r.unpriced_requests == r.requests && r.requests > 0 => "unpriced".into(),
        (false, false) => usd(0.0),
    }
}

/// `$2.00`, `~$2.00` when a part of the cost or a count is estimated, `n/a` when unknown.
fn per_result(v: Option<f64>, estimated: bool) -> String {
    match v {
        None => "n/a".into(),
        Some(v) if estimated => format!("~{}", usd(v)),
        Some(v) => usd(v),
    }
}

/// The four outcome cells of a row of a grouping other than by model or day.
fn outcome_cells(r: &CostRow) -> Vec<String> {
    let measured = r.outcome_measured == Some(true);
    let estimated = r.outcome_estimated();
    vec![
        output::bound(r.commits, measured),
        output::bound(r.pull_requests, measured),
        per_result(r.usd_per_commit, estimated),
        per_result(r.usd_per_pull_request, estimated),
    ]
}

fn share(r: &CostRow, total: f64) -> String {
    if total <= 0.0 {
        return "-".into();
    }
    format!("{:.0}%", r.total_usd() * 100.0 / total)
}

pub struct Params<'a> {
    /// The zone the days of `--by day` are counted in and the start times of the session table are
    /// shown in.
    pub tz: &'a TimeZone,
    pub price_file: Option<&'a Path>,
    pub by: CostBy,
    pub what_if: Option<&'a str>,
    pub without: &'a [String],
    pub top: usize,
}

/// The actual cost is marked like the rows of the report `r`.
fn what_if_table(w: &WhatIfReport, r: &CostReport) -> Vec<Vec<String>> {
    w.rows
        .iter()
        .map(|x| (x, r.priced_as_models.get(&x.model).map(|p| &p.priced_as)))
        .map(|(x, key)| {
            let priced_as = key.map(|k| (x.model.clone(), k.clone()));
            (x, priced_as.into_iter().collect::<BTreeMap<_, _>>())
        })
        .chain(std::iter::once((&w.total, r.total.priced_as.clone())))
        .map(|(x, priced_as)| {
            let diff = x.what_if_usd - x.actual_usd;
            vec![
                x.model.clone(),
                output::number(x.requests),
                marked(format!("~{}", usd(x.actual_usd)), &priced_as),
                format!("~{}", usd(x.what_if_usd)),
                format!("{}{}", if diff < 0.0 { "-" } else { "+" }, usd(diff.abs())),
                if x.actual_usd > 0.0 {
                    format!("{:+.0}%", diff * 100.0 / x.actual_usd)
                } else {
                    "-".into()
                },
                output::number(x.excluded_requests),
            ]
        })
        .collect()
}

const WITHOUT_HEADER: [&str; 6] = [
    "item",
    "kind",
    "installations",
    "requests",
    "tokens",
    "cost",
];

fn without_table(w: &WithoutReport, display: output::Display) -> Vec<Vec<String>> {
    let kind = |k| match k {
        agentlens_core::analyzers::unused::UnusedKind::Skill => "skill",
        agentlens_core::analyzers::unused::UnusedKind::Agent => "agent",
        agentlens_core::analyzers::unused::UnusedKind::McpServer => "mcp-server",
    };
    let cost = |amount: f64, unpriced: u64| {
        if unpriced > 0 {
            format!("~{} (+{unpriced} unpriced)", usd(amount))
        } else {
            format!("~{}", usd(amount))
        }
    };
    let mut rows: Vec<Vec<String>> = w
        .rows
        .iter()
        .map(|x| {
            vec![
                x.item.clone(),
                kind(x.kind).into(),
                output::number(u64::from(x.installations)),
                output::number(x.requests),
                format!("~{}", display.count(x.tokens.count)),
                cost(x.cost_usd, x.unpriced_requests),
            ]
        })
        .collect();
    rows.push(vec![
        "total".into(),
        String::new(),
        String::new(),
        output::number(w.total.requests),
        format!("~{}", display.count(w.total.tokens.count)),
        cost(w.total.cost_usd, w.total.unpriced_requests),
    ]);
    rows
}

const WHAT_IF_HEADER: [&str; 7] = [
    "model",
    "requests",
    "actual",
    "what-if",
    "difference",
    "change",
    "excluded",
];

fn session_money(s: &SessionCost) -> String {
    marked(session_amount(s), &s.priced_as)
}

fn session_amount(s: &SessionCost) -> String {
    if !s.cost_known() {
        return if s.requests == 0 { "n/a" } else { "unpriced" }.into();
    }
    match (s.measured_usd > 0.0, s.estimated_usd > 0.0) {
        (true, true) => format!("{} + ~{}", usd(s.measured_usd), usd(s.estimated_usd)),
        (false, true) => format!("~{}", usd(s.estimated_usd)),
        (true, false) => usd(s.measured_usd),
        (false, false) => usd(0.0),
    }
}

/// AI credits (their own unit, never USD); nothing when the client recorded none.
fn credits(v: f64) -> String {
    if v > 0.0 {
        format!("{v:.2}")
    } else {
        String::new()
    }
}

fn duration(ms: Option<u64>) -> String {
    let Some(ms) = ms else {
        return "n/a".into();
    };
    let minutes = ms / 60_000;
    if minutes >= 60 {
        format!("{}h{:02}m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

/// `cell` of a session-level figure, `n/a` when the session does not end in the period.
fn whole_session(s: &SessionCost, cell: String) -> String {
    if s.ended_in_period {
        cell
    } else {
        "n/a".into()
    }
}

fn session_table(r: &CostReport, top: usize, tz: &TimeZone, display: output::Display) {
    let shown = if top == 0 {
        r.sessions.len()
    } else {
        top.min(r.sessions.len())
    };
    let with_credits = r.sessions.iter().any(|s| s.ai_credits > 0.0);
    let with_unended = r.sessions.iter().any(|s| !s.ended_in_period);
    let rows: Vec<Vec<String>> = r
        .sessions
        .iter()
        .take(shown)
        .map(|s| {
            let mut row = vec![
                s.session.clone(),
                s.source.id().to_owned(),
                s.project
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "n/a".into()),
                s.started_at
                    .map(|t| {
                        t.to_zoned(tz.clone())
                            .strftime("%Y-%m-%d %H:%M")
                            .to_string()
                    })
                    .unwrap_or_else(|| "n/a".into()),
                s.issue.clone().unwrap_or_default(),
                s.models.join(", "),
                whole_session(s, duration(s.duration_ms)),
                output::number(s.requests),
                output::number(s.main_requests),
                whole_session(s, display.count(s.peak_context)),
                display.count(s.input),
                display.count(s.cache_read),
                display.count(s.cache_write),
                display.count(s.output),
                session_money(s),
                s.subagent_share()
                    .map(|v| format!("{:.0}%", v * 100.0))
                    .unwrap_or_else(|| "n/a".into()),
            ];
            if with_credits {
                row.push(credits(s.ai_credits));
            }
            let estimated = s.outcome_estimated();
            for cell in [
                output::bound(s.commits, s.outcome_measured),
                output::bound(s.pull_requests, s.outcome_measured),
                per_result(s.usd_per_commit, estimated),
                per_result(s.usd_per_pull_request, estimated),
            ] {
                row.push(whole_session(s, cell));
            }
            if with_unended {
                row.push(if s.ended_in_period { "yes" } else { "no" }.into());
            }
            row
        })
        .collect();
    let mut header = vec![
        "session",
        "source",
        "project",
        "started",
        "issue",
        "models",
        "duration",
        "requests",
        "main",
        "peak context",
        "input",
        "cache read",
        "cache write",
        "output",
        "cost",
        "subagent share",
    ];
    if with_credits {
        header.push("AI credits");
    }
    header.extend(["commits", "pull requests", "per commit", "per pull request"]);
    if with_unended {
        header.push("ended in period");
    }
    println!("{}", output::table(&header, rows, 6));
    if shown < r.sessions.len() {
        println!(
            "{} more rows; use --top 0, --format json or csv to see them all.",
            r.sessions.len() - shown
        );
    }
    println!(
        "Total {} over {} sessions. Cost without `~` was reported by the client; `~` was computed from the price table (ADR 0002). `n/a` means the cost is unknown, not zero. Commits and pull requests are what the session delivered; `~` means they were read from its `git commit` and `gh pr create` tool calls, so at least that many. The cost per commit and per pull request is the cost of the whole session divided by the count; `n/a` without a commit or without a price.",
        money(&r.total),
        r.sessions.len()
    );
    if with_unended {
        println!(
            "Requests, tokens and cost are those of the period. A session that did not end in the period (`no` in the last column) has no duration, peak context, commits and pull requests here: they belong to the period in which it ends."
        );
    }
    print_priced_as(&r.priced_as_models);
    if !r.unpriced_models.is_empty() {
        let list: Vec<String> = r
            .unpriced_models
            .iter()
            .map(|(m, n)| format!("{m} ({n})"))
            .collect();
        println!("No price for: {}.", list.join(", "));
    }
}

fn print_without(without: &Option<WithoutReport>, display: output::Display) {
    let Some(w) = without else {
        return;
    };
    println!("\nWhat would removing these items save?");
    if !w.rows.is_empty() {
        println!(
            "{}",
            output::table(&WITHOUT_HEADER, without_table(w, display), 1)
        );
    }
    for n in &w.notes {
        println!("{n}");
    }
    for warning in &w.warnings {
        eprintln!("warning: {warning}");
    }
}

pub fn run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    params: Params,
    display: output::Display,
) -> Result<()> {
    let Params {
        price_file,
        by,
        what_if,
        without,
        top,
        tz,
    } = params;
    let (group, label) = match by {
        CostBy::Model => (Grouping::Model, "model"),
        CostBy::Project => (Grouping::Project, "project"),
        CostBy::Branch => (Grouping::Branch, "branch"),
        CostBy::Issue => (Grouping::Issue, "issue"),
        CostBy::Session => (Grouping::Session, "session"),
        CostBy::Day => (Grouping::Day, "day"),
    };
    let table = prices::load(env, price_file).map_err(|e| anyhow!("cannot load prices: {e}"))?;
    if let Some(model) = what_if
        && table.lookup(model).is_none()
    {
        bail!("no price for the what-if model `{model}`; add it to a price file (--prices FILE)");
    }
    let without = cost_without::parse_items(without).map_err(|e| anyhow!(e))?;
    let run = cost_run(
        registry, env, filter, only, roles, &table, group, what_if, &without, tz,
    );
    let r = &run.report;

    match display.format {
        Format::Json => {
            let mut v = serde_json::to_value(r)?;
            if let (Some(w), Some(obj)) = (&run.what_if, v.as_object_mut()) {
                obj.insert("what_if".into(), serde_json::to_value(w)?);
            }
            if let (Some(w), Some(obj)) = (&run.without, v.as_object_mut()) {
                obj.insert("without".into(), serde_json::to_value(w)?);
            }
            display.print_json(&v)?;
        }
        Format::Csv if run.without.is_some() => {
            let w = run.without.as_ref().expect("checked");
            print!("{}", export::csv::without(w)?);
        }
        Format::Csv if run.what_if.is_some() => {
            let w = run.what_if.as_ref().expect("checked");
            print!("{}", export::csv::what_if(w)?);
        }
        Format::Csv if group == Grouping::Session => {
            print!("{}", export::csv::session_cost(&r.sessions)?)
        }
        Format::Csv => print!("{}", export::csv::cost(&r.rows, label)?),
        Format::Table if group == Grouping::Session => {
            session_table(r, top, tz, display);
            if let Some(w) = &run.what_if {
                println!("\nWhat if everything ran on {}?", w.target);
                println!("{}", output::table(&WHAT_IF_HEADER, what_if_table(w, r), 1));
            }
            print_without(&run.without, display);
        }
        Format::Table => {
            let total = r.total.total_usd();
            let with_credits = r.total.ai_credits > 0.0;
            // A session delivers once however many models it used or days it ran: no outcome.
            let with_outcome = !matches!(group, Grouping::Model | Grouping::Day);
            let cells = |x: &CostRow, key: String, share: String| {
                let mut cells = vec![
                    key,
                    output::number(x.requests),
                    display.count(x.input + x.cache_read + x.cache_write),
                    display.count(x.output),
                    money(x),
                    share,
                    if x.premium_requests > 0.0 {
                        format!("{:.1}", x.premium_requests)
                    } else {
                        String::new()
                    },
                ];
                if with_credits {
                    cells.push(credits(x.ai_credits));
                }
                if with_outcome {
                    cells.extend(outcome_cells(x));
                }
                cells
            };
            let mut rows: Vec<Vec<String>> = r
                .rows
                .iter()
                .map(|x| cells(x, x.key.clone(), share(x, total)))
                .collect();
            rows.push(cells(&r.total, "total".into(), String::new()));
            let mut header = vec![
                label,
                "requests",
                "input",
                "output",
                "cost",
                "share",
                "premium requests",
            ];
            if with_credits {
                header.push("AI credits");
            }
            if with_outcome {
                header.extend(["commits", "pull requests", "per commit", "per pull request"]);
            }
            println!("{}", output::table(&header, rows, 1));
            println!(
                "Cost without `~` was reported by the client; `~` was computed from the price table (ADR 0002). Cache writes are priced as 5-minute writes, except 1-hour writes that the client reports."
            );
            if with_outcome {
                println!(
                    "Commits and pull requests are what the sessions that ended in the period delivered, and the cost per result is the whole cost of these sessions divided by the count; `~` means a part was read from `git commit` and `gh pr create` tool calls (at least that many) or the cost is estimated. `n/a` means unknown, not zero: no commit, no price, no session that ended in the period, or a source that does not record them."
                );
                if r.rows.iter().chain([&r.total]).any(|x| x.outcome_partial) {
                    println!(
                        "The counts leave out sessions of sources without commit data (VS Code Copilot, OpenTelemetry)."
                    );
                }
            }
            if let Some(u) = &r.undated {
                print_undated(u);
            }
            print_priced_as(&r.priced_as_models);
            if !r.unpriced_models.is_empty() {
                let list: Vec<String> = r
                    .unpriced_models
                    .iter()
                    .map(|(m, n)| format!("{m} ({n})"))
                    .collect();
                println!(
                    "No price for: {}. Add them to {} or pass --prices FILE.",
                    list.join(", "),
                    prices::user_file(env).display()
                );
            }
            if let Some(w) = &run.what_if {
                println!("\nWhat if everything ran on {}?", w.target);
                println!("{}", output::table(&WHAT_IF_HEADER, what_if_table(w, r), 1));
                println!(
                    "Same tokens, priced with the prices of {}. `excluded` requests have no actual price and are left out of both sides.",
                    w.target
                );
            }
            print_without(&run.without, display);
            if r.total.premium_requests > 0.0 {
                println!(
                    "Premium requests are a plan allowance, not money, and are not part of the cost."
                );
            }
            if with_credits {
                println!(
                    "AI credits were reported by the client (measured). They are not USD and are not part of the cost."
                );
            }
        }
    }
    if run.warnings > 0 {
        eprintln!(
            "{} warnings while reading sessions (run `agentlens scan` for details)",
            run.warnings
        );
    }
    for e in &run.errors {
        eprintln!("error: {e}");
    }
    Ok(())
}
