mod advise;
mod budget;
mod compare;
mod context;
mod cost;
mod counter;
mod efficiency;
mod flow;
mod import_otel;
mod mcp_setup;
mod report;
mod resources;
mod scan;
mod skills;
mod status;
mod tips;
mod trend;
mod unused;

use std::process::ExitCode;

use agentlens_core::adapters::registry_with_otel;
use agentlens_core::api::Filters;
use agentlens_core::env::Env;
use anyhow::{Context, Result, bail};

use crate::args::{Cli, Command, Format};

pub fn run(cli: Cli) -> Result<ExitCode> {
    if cli.envelope && cli.format != Format::Json {
        bail!("--envelope needs --format json");
    }
    let env =
        Env::from_system().context("cannot determine the home directory (HOME or USERPROFILE)")?;
    let registry = registry_with_otel(cli.otel.clone());
    let display = crate::output::Display {
        format: cli.format,
        rounded: cli.rounded,
        envelope: cli.envelope,
    };
    // A budget has its own window and selection: a wrong `--since` is no error there, it is ignored.
    let mut filters = match cli.command {
        Command::Budget { .. } => Filters {
            tz: cli.tz.clone(),
            ..Filters::default()
        },
        // The status has no end: a wrong `--until` is no error either.
        Command::Status => Filters {
            until: None,
            ..cli.filters()
        },
        _ => cli.filters(),
    };
    let selection = filters
        .resolve_named(jiff::Timestamp::now(), ("--since", "--until", "--tz"))
        .map_err(anyhow::Error::msg)?;
    let (filter, tz) = (selection.filter, selection.tz);
    if let Some(warning) = selection.warning {
        eprintln!("warning: {warning}");
        // Said once: the analyses that resolve the filters again are told the zone.
        filters.tz = Some("UTC".into());
    }
    let counter = counter::Counter::new(&env, cli.exact, cli.exact_model.as_deref())?;
    let est = counter.estimator();
    let mut status = ExitCode::SUCCESS;
    let result = match cli.command {
        Command::Budget { check } => {
            let ctx = agentlens_core::api::Context { env, registry };
            budget::run(&ctx, &cli, filters.tz.as_deref(), check, display).map(|code| status = code)
        }
        Command::Status => {
            let ctx = agentlens_core::api::Context { env, registry };
            status::run(&ctx, &cli, &filters, display)
        }
        Command::ImportOtel { file } => import_otel::run(&env, &file, display),
        Command::McpSetup {
            clients,
            write,
            remove,
            binary,
            yes,
        } => mcp_setup::run(
            &env,
            mcp_setup::Params {
                clients: &clients,
                write,
                remove,
                binary: binary.as_deref(),
                yes,
            },
        ),
        Command::Scan => scan::run(&registry, &env, &filter, &cli.source, display),
        Command::Skills => skills::run(&registry, &env, &filter, &cli.source, est, &tz, display),
        Command::Advise => advise::run(&registry, &env, &filter, &cli.source, est, display),
        Command::Tips { limit, changed_at } => {
            let ctx = agentlens_core::api::Context { env, registry };
            tips::run(&ctx, &filters, limit, changed_at.as_deref(), display)
        }
        Command::Compare { role } => {
            compare::run(&registry, &env, &filter, &cli.source, &role, est, display)
        }
        Command::Trend { against } => {
            let ctx = agentlens_core::api::Context { env, registry };
            trend::run(&ctx, &filters, against.as_deref(), &tz, display)
        }
        Command::Context { kind } => {
            context::run(&registry, &env, &filter, &cli.source, est, kind, display)
        }
        Command::Cost {
            by,
            prices,
            what_if,
            without,
            top,
            role,
        } => cost::run(
            &registry,
            &env,
            &filter,
            &cli.source,
            &role,
            cost::Params {
                tz: &tz,
                price_file: prices.as_deref(),
                by,
                what_if: what_if.as_deref(),
                without: &without,
                top,
            },
            display,
        ),
        Command::Efficiency {
            by,
            top,
            prices,
            section,
            role,
        } => efficiency::run(
            &registry,
            &env,
            &filter,
            &cli.source,
            &role,
            efficiency::Params {
                price_file: prices.as_deref(),
                by,
                top,
                section,
            },
            display,
        ),
        Command::Flow { section, top, role } => flow::run(
            &registry,
            &env,
            &filter,
            &cli.source,
            &role,
            section,
            top,
            display,
        ),
        Command::Resources { by, top } => {
            let ctx = agentlens_core::api::Context { env, registry };
            resources::run(&ctx, &filters, by, top, display)
        }
        Command::Unused { days, all } => {
            // The period ends at --until, or now.
            let filter =
                agentlens_core::api::with_unused_window(filter, days, jiff::Timestamp::now(), &tz)
                    .map_err(anyhow::Error::msg)?;
            unused::run(&registry, &env, &filter, &cli.source, est, all, display)
        }
        Command::Report { html } => {
            report::run(&registry, &env, &filter, &cli.source, est, &tz, &html)
        }
    };
    counter.finish();
    result.map(|()| status)
}
