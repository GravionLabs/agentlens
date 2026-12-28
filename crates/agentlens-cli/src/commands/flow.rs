use agentlens_core::adapter::{Registry, SessionFilter};
use agentlens_core::analyzers::calls::{CallEdge, CallNode, NodeKind};
use agentlens_core::analyzers::flow::{HooksReport, RetryLoop, SessionGrowth, ToolErrors};
use agentlens_core::env::Env;
use agentlens_core::export;
use agentlens_core::model::Source;
use agentlens_core::pipeline::{FlowRun, flow_run, session_call_tree};
use anyhow::{Result, bail};
use serde_json::json;

use crate::args::{FlowSection, Format};
use crate::output;

fn project(p: &Option<std::path::PathBuf>) -> String {
    p.as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "-".into())
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

fn shown(top: usize, len: usize) -> usize {
    if top == 0 { len } else { top.min(len) }
}

fn more(top: usize, len: usize) {
    if shown(top, len) < len {
        println!(
            "{} more rows; use --top 0, --format json or csv to see them all.",
            len - shown(top, len)
        );
    }
}

fn rate(t: &ToolErrors) -> String {
    if t.calls == 0 {
        return "-".into();
    }
    format!("{:.1}%", t.errors as f64 * 100.0 / t.calls as f64)
}

fn growth_table(growth: &[SessionGrowth], top: usize, display: output::Display) {
    let rows = growth
        .iter()
        .take(shown(top, growth.len()))
        .map(|g| {
            // Context sizes, the limit and the files are those of a whole session: not of a period in
            // which it does not end.
            let whole = |v: String| {
                if g.ended_in_period {
                    v
                } else {
                    "n/a".to_owned()
                }
            };
            vec![
                g.source.id().to_owned(),
                short(&g.session),
                project(&g.project),
                g.model.clone().unwrap_or_else(|| "-".into()),
                g.requests.to_string(),
                whole(display.count(g.first_tokens)),
                whole(display.count(g.last_tokens)),
                whole(display.count(g.peak_tokens)),
                g.compactions
                    .iter()
                    .map(|c| display.count(*c))
                    .collect::<Vec<_>>()
                    .join(" "),
                whole(if g.near_limit { "yes" } else { "" }.to_owned()),
                whole(output::bound(g.files_written, g.files_measured)),
                whole(output::bound(g.files_read, false)),
            ]
        })
        .collect();
    println!("Context growth");
    println!(
        "{}",
        output::table(
            &[
                "source",
                "session",
                "project",
                "model",
                "requests",
                "first",
                "last",
                "peak",
                "size before compaction",
                "near limit",
                "files written",
                "files read",
            ],
            rows,
            4
        )
    );
    println!(
        "Measured context size (input + cache) of main-agent requests; sorted by peak. `near limit` = at least 90% of the model's context window (documented, or set in prices.json), or of the largest size at which that model was compacted if it has no window or the window does not fit."
    );
    println!(
        "Files: distinct files the session wrote and read. ~ = counted from tool calls, a lower bound (a file changed by a shell command is not seen); n/a = the source does not record them."
    );
    if growth.iter().any(|g| !g.ended_in_period) {
        println!(
            "n/a also marks what only a whole session has (context sizes, limit, files) when the session does not end in the period."
        );
    }
    more(top, growth.len());
}

fn errors_table(tools: &[ToolErrors], loops: &[RetryLoop], top: usize) {
    let rows = tools
        .iter()
        .take(shown(top, tools.len()))
        .map(|t| {
            vec![
                t.source.id().to_owned(),
                t.tool.clone(),
                output::number(t.calls),
                output::number(t.errors),
                rate(t),
                output::number(t.unknown),
                t.loops.to_string(),
            ]
        })
        .collect();
    println!("Tool errors");
    println!(
        "{}",
        output::table(
            &[
                "source",
                "tool",
                "calls",
                "errors",
                "error rate",
                "unknown",
                "retry loops"
            ],
            rows,
            2
        )
    );
    println!("`unknown` calls have no recorded outcome and are not counted as errors.");
    more(top, tools.len());
    if !loops.is_empty() {
        let rows = loops
            .iter()
            .take(shown(top, loops.len()))
            .map(|l| {
                vec![
                    l.source.id().to_owned(),
                    short(&l.session),
                    l.tool.clone(),
                    l.input.clone().unwrap_or_else(|| "-".into()),
                    l.calls.to_string(),
                    l.errors.to_string(),
                ]
            })
            .collect();
        println!("\nRetry loops (3 or more adjacent identical calls, the first two failed)");
        println!(
            "{}",
            output::table(
                &["source", "session", "tool", "input", "calls", "errors"],
                rows,
                4
            )
        );
        more(top, loops.len());
    }
}

fn seconds(ms: u64) -> String {
    format!("{:.1}", ms as f64 / 1000.0)
}

fn hooks_table(r: &HooksReport, top: usize) {
    println!("Hooks and permission prompts");
    if !r.hooks.is_empty() {
        let rows = r
            .hooks
            .iter()
            .take(shown(top, r.hooks.len()))
            .map(|h| {
                vec![
                    h.source.id().to_owned(),
                    h.hook.clone(),
                    output::number(h.runs),
                    output::number(h.failures),
                    output::number(h.unknown),
                    seconds(h.total_ms),
                ]
            })
            .collect();
        println!(
            "{}",
            output::table(
                &[
                    "source",
                    "hook",
                    "runs",
                    "failures",
                    "no outcome",
                    "runtime (s)"
                ],
                rows,
                2
            )
        );
        more(top, r.hooks.len());
    }
    if !r.permissions.is_empty() {
        let rows = r
            .permissions
            .iter()
            .map(|p| {
                vec![
                    p.source.id().to_owned(),
                    output::number(p.prompts),
                    output::number(p.answered),
                    seconds(p.total_wait_ms),
                ]
            })
            .collect();
        println!(
            "{}",
            output::table(
                &["source", "permission prompts", "answered", "wait (s)"],
                rows,
                1
            )
        );
    }
    if !r.permissions.is_empty() {
        println!(
            "Permission wait is the time until the answer, including the time the user was away."
        );
    }
    for (source, n) in &r.unavailable {
        println!(
            "{}: not available, the client records neither hooks nor permission prompts ({n} sessions).",
            source.id()
        );
    }
}

fn detail_line(n: &CallNode, display: output::Display) -> Option<String> {
    let name = n.name.as_deref();
    let count = n.count.unwrap_or(1);
    let mut line = match n.kind {
        NodeKind::ToolCalls => match name {
            Some(t) => format!("{t} x{count}"),
            None => format!("tool calls x{count}"),
        },
        NodeKind::SkillLoad => {
            let mut l = match name {
                Some(s) => format!("skill {s}"),
                None => format!("skill loads x{count}"),
            };
            if let Some(t) = n.trigger {
                l.push_str(&format!(" ({})", format!("{t:?}").to_lowercase()));
            }
            if let Some(t) = n.tokens_estimated {
                l.push_str(&format!(", ~{} tokens", display.count(t)));
            }
            l
        }
        NodeKind::Compaction => "compaction".to_owned(),
        _ => return None,
    };
    if let Some(f) = n.failed.filter(|f| *f > 0) {
        line.push_str(&format!(", {f} failed"));
    }
    if let Some(ms) = n.duration_ms {
        line.push_str(&format!(", {}s", seconds(ms)));
    }
    Some(line)
}

fn node_line(n: &CallNode, display: output::Display) -> String {
    if let Some(l) = detail_line(n, display) {
        return l;
    }
    let id = n.agent_id.as_deref().map(short).unwrap_or_default();
    let kind = match n.kind {
        NodeKind::Main => "main",
        NodeKind::Agent => "agent",
        NodeKind::ForkedSkill => "forked-skill",
        NodeKind::SkillLoad | NodeKind::Compaction | NodeKind::ToolCalls => unreachable!(),
    };
    let est = if n.measured { "" } else { "~" };
    let usd = n.usd_measured + n.usd_estimated;
    let cost = if n.unpriced_requests > 0 && usd == 0.0 {
        "n/a".to_owned()
    } else {
        format!("{}${usd:.4}", if n.usd_estimated > 0.0 { "~" } else { "" })
    };
    let mut parts = vec![format!("{kind} {}", n.role)];
    if !id.is_empty() {
        parts.push(id);
    }
    if let Some(t) = &n.agent_type {
        parts.push(format!("type {t}"));
    }
    if let Some(d) = n.depth {
        parts.push(format!("depth {d}"));
    }
    if let Some(m) = &n.model {
        parts.push(m.clone());
    }
    if let Some(s) = n.started_at {
        parts.push(format!("start {s}"));
    }
    parts.push(match n.duration_ms {
        Some(ms) => format!("{}s", seconds(ms)),
        None => "duration n/a".into(),
    });
    parts.push(format!(
        "{} requests, in {est}{}, cache read {est}{}, cache write {est}{}, out {est}{}, {cost}",
        n.requests,
        display.count(n.input),
        display.count(n.cache_read),
        display.count(n.cache_write),
        display.count(n.output),
    ));
    if !n.linked {
        parts.push("linked: false".into());
    }
    parts.join(" | ")
}

fn print_tree(n: &CallNode, prefix: &str, last: Option<bool>, display: output::Display) {
    match last {
        None => println!("{}", node_line(n, display)),
        Some(last) => println!(
            "{prefix}{}{}",
            if last { "`- " } else { "|- " },
            node_line(n, display)
        ),
    }
    let child_prefix = match last {
        None => String::new(),
        Some(last) => format!("{prefix}{}", if last { "   " } else { "|  " }),
    };
    for (i, c) in n.children.iter().enumerate() {
        print_tree(c, &child_prefix, Some(i + 1 == n.children.len()), display);
    }
}

fn edges_table(edges: &[CallEdge], top: usize, display: output::Display) {
    println!("Call graph");
    let rows = edges
        .iter()
        .take(shown(top, edges.len()))
        .map(|e| {
            let est = if e.measured { "" } else { "~" };
            let usd = e.usd_measured + e.usd_estimated;
            let cost = if e.unpriced_requests > 0 && usd == 0.0 {
                "n/a".to_owned()
            } else {
                format!("{}${usd:.4}", if e.usd_estimated > 0.0 { "~" } else { "" })
            };
            vec![
                e.from.clone(),
                e.to.clone(),
                if e.linked { "yes" } else { "no" }.to_owned(),
                output::number(e.runs),
                output::number(e.sessions),
                output::number(e.requests),
                format!("{est}{}", display.count(e.input)),
                format!("{est}{}", display.count(e.cache_read)),
                format!("{est}{}", display.count(e.cache_write)),
                format!("{est}{}", display.count(e.output)),
                cost,
            ]
        })
        .collect();
    println!(
        "{}",
        output::table(
            &[
                "from",
                "to",
                "linked",
                "runs",
                "sessions",
                "requests",
                "input",
                "cache read",
                "cache write",
                "output",
                "cost",
            ],
            rows,
            3
        )
    );
    println!(
        "An edge is the runs of `to` that `from` started (the main agent or a role); figures are those of the started runs only. ~ = estimated; `linked: no` = the caller is unknown, so the runs hang under the main agent."
    );
    more(top, edges.len());
}

fn calls(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    top: usize,
    display: output::Display,
) -> Result<()> {
    let prices = prices_or_bundled(env);
    let [id] = filter.session.as_slice() else {
        let run = flow_run(registry, env, filter, only, roles, &prices);
        match display.format {
            Format::Json => display.print_json(&json!({ "calls": run.calls }))?,
            Format::Csv => print!("{}", export::csv::calls(&run.calls.edges)?),
            Format::Table => edges_table(&run.calls.edges, top, display),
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
        return Ok(());
    };
    if display.format == Format::Csv {
        bail!("--format csv is not available for one session; use --format json");
    }
    let tree =
        session_call_tree(registry, env, filter, only, id, &prices).map_err(anyhow::Error::msg)?;
    if display.format == Format::Json {
        display.print_json(&json!({ "call_tree": tree }))?;
        return Ok(());
    }
    println!(
        "Call tree of session {} ({})",
        tree.session,
        tree.source.id()
    );
    print_tree(&tree.root, "", None, display);
    if let Some(n) = tree.thinned_from {
        println!("Thinned from {n} nodes: neighboring detail nodes of an agent are merged.");
    }
    println!(
        "Own figures per node; indented lines are what an agent did (tool calls in a row, skill loads, compactions) and carry no requests or cost. ~ = estimated (tokens or cost not reported by the client); `linked: false` = the caller of the run is unknown, so it hangs under the main agent."
    );
    Ok(())
}

/// A broken price file does not stop the flow: the bundled prices and windows are used.
fn prices_or_bundled(env: &Env) -> agentlens_core::prices::PriceTable {
    let (prices, warning) = agentlens_core::prices::load_or_bundled(env, None);
    if let Some(warning) = warning {
        eprintln!("warning: {warning}");
    }
    prices
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    section: FlowSection,
    top: usize,
    display: output::Display,
) -> Result<()> {
    if section == FlowSection::Calls {
        return calls(registry, env, filter, only, roles, top, display);
    }
    if display.format == Format::Csv && section == FlowSection::All {
        bail!("--format csv holds one table; choose it with --section growth|errors|hooks|calls");
    }
    let prices = prices_or_bundled(env);
    let run: FlowRun = flow_run(registry, env, filter, only, roles, &prices);
    let want = |s: FlowSection| section == FlowSection::All || section == s;

    match display.format {
        Format::Json => {
            let mut v = serde_json::Map::new();
            if want(FlowSection::Growth) {
                v.insert("growth".into(), json!(run.growth));
            }
            if want(FlowSection::Errors) {
                v.insert("errors".into(), json!(run.tool_errors));
            }
            if want(FlowSection::Hooks) {
                v.insert("hooks".into(), json!(run.hooks));
            }
            if section == FlowSection::All {
                v.insert("calls".into(), json!(run.calls));
            }
            display.print_json(&v)?;
        }
        Format::Csv => match section {
            FlowSection::Growth => print!("{}", export::csv::growth(&run.growth.sessions)?),
            FlowSection::Errors => print!("{}", export::csv::errors(&run.tool_errors.tools)?),
            _ => print!("{}", export::csv::hooks(&run.hooks.hooks)?),
        },
        Format::Table => {
            if want(FlowSection::Growth) {
                growth_table(&run.growth.sessions, top, display);
            }
            if want(FlowSection::All) {
                println!();
            }
            if want(FlowSection::Errors) {
                errors_table(&run.tool_errors.tools, &run.tool_errors.loops, top);
            }
            if want(FlowSection::All) {
                println!();
            }
            if want(FlowSection::Hooks) {
                hooks_table(&run.hooks, top);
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
