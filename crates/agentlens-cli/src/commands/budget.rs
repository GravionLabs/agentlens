//! `agentlens budget`: the report of `api::budget` as a table, JSON or CSV, and with `--check` its
//! states as an exit status. The rules of a budget are those of the core.

use std::path::Path;
use std::process::ExitCode;

use agentlens_core::analyzers::budget::{BudgetReport, BudgetState, BudgetUse};
use agentlens_core::api::{self, Context};
use agentlens_core::{budgets, export};
use anyhow::{Result, anyhow};

use crate::args::{Cli, Format};
use crate::output;

/// `--check`: a budget is exceeded. 1 is an error and 2 a wrong argument.
const EXCEEDED: u8 = 3;
/// `--check`: none is exceeded and at least one is in `warning`.
const WARNING: u8 = 4;

/// The exit status of `--check`. An `unknown` budget does not change it.
fn status(report: &BudgetReport) -> u8 {
    let any = |state| report.budgets.iter().any(|b| b.state == state);
    if any(BudgetState::Exceeded) {
        EXCEEDED
    } else if any(BudgetState::Warning) {
        WARNING
    } else {
        0
    }
}

fn usd(v: f64) -> String {
    format!("${v:.2}")
}

/// The cost so far as `cost` writes it: `$1.50`, `~$1.50`, `$1.50 + ~$2.00`, `unpriced`.
fn cost(b: &BudgetUse) -> String {
    if !b.cost_known() {
        return "unpriced".into();
    }
    match (b.measured_usd > 0.0, b.estimated_usd > 0.0) {
        (true, true) => format!("{} + ~{}", usd(b.measured_usd), usd(b.estimated_usd)),
        (false, true) => format!("~{}", usd(b.estimated_usd)),
        _ => usd(b.measured_usd),
    }
}

fn row(b: &BudgetUse) -> Vec<String> {
    // An estimate as soon as a part of the cost is one.
    let tilde = if b.estimated_usd > 0.0 { "~" } else { "" };
    vec![
        b.name.clone(),
        b.per.id().to_owned(),
        usd(b.amount_usd),
        cost(b),
        b.used_percent
            .map(|v| format!("{tilde}{v:.0}%"))
            .unwrap_or_else(|| "n/a".into()),
        b.projected_usd
            .map(|v| format!("~{}", usd(v)))
            .unwrap_or_else(|| "n/a".into()),
        b.state.id().to_owned(),
    ]
}

/// `claude-x (2), claude-y (1)`
fn models(b: &BudgetUse) -> String {
    let list: Vec<String> = b
        .unpriced_models
        .iter()
        .map(|(model, requests)| format!("{model} ({})", output::number(*requests)))
        .collect();
    list.join(", ")
}

/// The line about requests without a price, one part per budget that has some: budgets overlap, so
/// their requests are not added up.
fn unpriced_line(report: &BudgetReport) -> Option<String> {
    let parts: Vec<String> = report
        .budgets
        .iter()
        .filter(|b| b.unpriced_requests > 0)
        .map(|b| {
            format!(
                "{}: {} of {}",
                b.name,
                output::number(b.unpriced_requests),
                models(b)
            )
        })
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "Requests without a price, not part of the cost: {}.",
            parts.join("; ")
        )
    })
}

/// The line about premium requests and AI credits, one part per budget that has some.
fn units_line(report: &BudgetReport) -> Option<String> {
    let parts: Vec<String> = report
        .budgets
        .iter()
        .filter_map(|b| {
            let mut units = Vec::new();
            if b.premium_requests > 0.0 {
                units.push(format!("{:.1} premium requests", b.premium_requests));
            }
            if b.ai_credits > 0.0 {
                units.push(format!("{:.2} AI credits", b.ai_credits));
            }
            (!units.is_empty()).then(|| format!("{}: {}", b.name, units.join(", ")))
        })
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "Premium requests and AI credits are units of their own and not part of the cost: {}.",
            parts.join("; ")
        )
    })
}

fn print_table(report: &BudgetReport) {
    let header = [
        "name",
        "window",
        "amount",
        "cost",
        "used",
        "projected",
        "state",
    ];
    let rows = report.budgets.iter().map(row).collect();
    println!("{}", output::table(&header, rows, 2));
    for line in [unpriced_line(report), units_line(report)]
        .into_iter()
        .flatten()
    {
        println!("{line}");
    }
}

/// What `--check` says on stderr about the budgets its status cannot judge completely.
fn check_notes(report: &BudgetReport) -> Vec<String> {
    let mut notes = Vec::new();
    for b in &report.budgets {
        if b.state == BudgetState::Unknown {
            notes.push(format!(
                "budget `{}` is unknown: no request of its window has a price",
                b.name
            ));
        }
        if b.unpriced_requests > 0 {
            notes.push(format!(
                "budget `{}` has {} unpriced requests that are not in its cost: {}",
                b.name,
                output::number(b.unpriced_requests),
                models(b)
            ));
        }
    }
    notes
}

fn no_budget(file: &Path) -> String {
    format!("No budget: add one to {}.", file.display())
}

/// The flags of the filter that were given: a budget has its own window and selection.
fn ignored(cli: &Cli) -> Vec<&'static str> {
    [
        ("--since", cli.since.is_some()),
        ("--until", cli.until.is_some()),
        ("--source", !cli.source.is_empty()),
        ("--project", cli.project.is_some()),
        ("--session", !cli.session.is_empty()),
    ]
    .into_iter()
    .filter_map(|(flag, given)| given.then_some(flag))
    .collect()
}

pub fn run(
    ctx: &Context,
    cli: &Cli,
    tz: Option<&str>,
    check: bool,
    display: output::Display,
) -> Result<ExitCode> {
    for flag in ignored(cli) {
        eprintln!("warning: {flag} is ignored: the budgets define the window and the selection");
    }
    let answer = api::budget(ctx, tz).map_err(|e| anyhow!(e))?;
    let report = &answer.data;
    match display.format {
        Format::Json => display.print_json(report)?,
        Format::Csv => print!("{}", export::csv::budget(report)?),
        Format::Table if !report.budgets.is_empty() => print_table(report),
        // A script that checks has nothing to hear about budgets nobody set.
        Format::Table if check => {}
        Format::Table => println!("{}", no_budget(&budgets::user_file(&ctx.env))),
    }
    if answer.warnings > 0 {
        eprintln!(
            "{} warnings while reading sessions (run `agentlens scan` for details)",
            answer.warnings
        );
    }
    for e in &answer.errors {
        eprintln!("error: {e}");
    }
    if !check {
        return Ok(ExitCode::SUCCESS);
    }
    for note in check_notes(report) {
        eprintln!("warning: {note}");
    }
    Ok(ExitCode::from(status(report)))
}

#[cfg(test)]
mod tests {
    use agentlens_core::budgets::BudgetPer;
    use jiff::Timestamp;

    use super::*;

    fn used(state: BudgetState) -> BudgetUse {
        BudgetUse {
            name: "month".into(),
            per: BudgetPer::Month,
            amount_usd: 10.0,
            source: None,
            project: None,
            warn_at_percent: 80.0,
            since: Timestamp::UNIX_EPOCH,
            until: Timestamp::UNIX_EPOCH,
            requests: 0,
            measured_usd: 0.0,
            estimated_usd: 0.0,
            used_percent: None,
            projected_usd: None,
            state,
            unpriced_requests: 0,
            unpriced_models: Default::default(),
            premium_requests: 0.0,
            ai_credits: 0.0,
        }
    }

    fn report(states: &[BudgetState]) -> BudgetReport {
        BudgetReport {
            budgets: states.iter().copied().map(used).collect(),
        }
    }

    #[test]
    fn the_worst_state_is_the_exit_status() {
        use BudgetState::{Exceeded, Ok, Unknown, Warning};
        assert_eq!(status(&report(&[])), 0);
        assert_eq!(status(&report(&[Ok, Unknown])), 0);
        assert_eq!(status(&report(&[Ok, Warning, Unknown])), 4);
        assert_eq!(status(&report(&[Warning, Exceeded, Ok])), 3);
    }

    #[test]
    fn a_row_keeps_measured_and_estimated_apart_and_marks_the_estimate() {
        let mut b = used(BudgetState::Warning);
        b.measured_usd = 1.5;
        b.estimated_usd = 7.0;
        b.used_percent = Some(85.0);
        b.projected_usd = Some(12.0);
        assert_eq!(
            row(&b),
            [
                "month",
                "month",
                "$10.00",
                "$1.50 + ~$7.00",
                "~85%",
                "~$12.00",
                "warning"
            ]
        );
        b.estimated_usd = 0.0;
        b.used_percent = Some(15.0);
        b.projected_usd = None;
        assert_eq!(row(&b)[3..6], ["$1.50", "15%", "n/a"]);
    }

    #[test]
    fn an_unknown_cost_is_never_zero() {
        let row = row(&used(BudgetState::Unknown));
        assert_eq!(row[3..], ["unpriced", "n/a", "n/a", "unknown"]);
    }

    #[test]
    fn premium_requests_and_credits_are_named_as_their_own_units() {
        let mut r = report(&[BudgetState::Ok]);
        assert_eq!(units_line(&r), None);
        r.budgets[0].premium_requests = 2.0;
        r.budgets[0].ai_credits = 0.5;
        assert_eq!(
            units_line(&r).unwrap(),
            "Premium requests and AI credits are units of their own and not part of the cost: \
             month: 2.0 premium requests, 0.50 AI credits."
        );
    }
}
