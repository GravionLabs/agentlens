use agentlens_core::adapter::{Registry, SessionFilter};
use agentlens_core::analyzers::unused::{UnusedItem, UnusedKind};
use agentlens_core::env::Env;
use agentlens_core::export;
use agentlens_core::model::Source;
use agentlens_core::pipeline::unused_run;
use agentlens_core::references::Reference;
use agentlens_core::tokens::TokenEstimator;
use anyhow::Result;

use crate::args::Format;
use crate::output;

fn kind(k: UnusedKind) -> &'static str {
    match k {
        UnusedKind::Skill => "skill",
        UnusedKind::Agent => "agent",
        UnusedKind::McpServer => "mcp-server",
    }
}

fn project(i: &UnusedItem) -> String {
    i.project
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "-".into())
}

fn clients(i: &UnusedItem) -> String {
    i.clients
        .iter()
        .map(|c| c.id())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    estimator: &dyn TokenEstimator,
    all: bool,
    display: output::Display,
) -> Result<()> {
    let run = unused_run(registry, env, filter, only, estimator);
    let items: Vec<&UnusedItem> = run
        .report
        .items
        .iter()
        .filter(|i| all || i.is_unused())
        .collect();

    match display.format {
        Format::Json => {
            let mut report = run.report.clone();
            report.items.retain(|i| all || i.is_unused());
            display.print_json(&report)?;
        }
        Format::Csv => print!("{}", export::csv::unused(&items)?),
        Format::Table => {
            let rows = items
                .iter()
                .map(|i| {
                    vec![
                        kind(i.kind).to_owned(),
                        i.name.clone(),
                        project(i),
                        clients(i),
                        if i.carried && i.uses == 0 {
                            "0 (carried)".to_owned()
                        } else {
                            i.uses.to_string()
                        },
                        output::number(i.requests),
                        i.overhead_tokens
                            .map(|t| display.tokens(t))
                            .unwrap_or_else(|| "unknown".into()),
                        i.referenced_by
                            .iter()
                            .map(Reference::label)
                            .collect::<Vec<_>>()
                            .join(", "),
                    ]
                })
                .collect();
            println!(
                "{}",
                output::table(
                    &[
                        "kind",
                        "name",
                        "project",
                        "clients",
                        "uses",
                        "requests",
                        "idle cost",
                        "referenced by"
                    ],
                    rows,
                    4
                )
            );
            println!(
                "~ estimated. referenced by = installed agents, commands and skills that name an unused skill (a mention does not prove use). idle cost = baseline tokens x requests that carried the item; `unknown` means the client reports no data for MCP servers."
            );
            if items.iter().any(|i| i.carried && i.uses == 0) {
                println!(
                    "0 (carried) = loaded before the period and still in the context of a request in it: not unused."
                );
            }
            println!("{} sessions in the period.", run.report.sessions);
        }
    }
    if run.warnings > 0 {
        eprintln!(
            "{} warnings while reading sessions and configuration",
            run.warnings
        );
    }
    for e in &run.errors {
        eprintln!("error: {e}");
    }
    Ok(())
}
