//! `agentlens status`: the session of `api::status` as one line or as JSON. Which session that is, is
//! the rule of the core. Everything else goes to stderr, so that a status line shows only the line.

use agentlens_core::analyzers::live::LiveSession;
use agentlens_core::api::{self, Context, Filters};
use anyhow::{Context as _, Result, anyhow, bail};

use crate::args::{Cli, Format};
use crate::output::{self, rounded_number};

/// The total cost, `~` when it is not all reported by the client: a part is estimated, or requests
/// without a price are missing from it. `n/a` when no request has a price.
fn cost(s: &LiveSession) -> String {
    if !s.cost_known() {
        return "n/a".into();
    }
    let tilde = if s.estimated_usd > 0.0 || s.unpriced_requests > 0 {
        "~"
    } else {
        ""
    };
    format!("{tilde}${:.2}", s.measured_usd + s.estimated_usd)
}

/// `$1.50 · 1.55 M tokens · context 84.21 k (42%)`
fn line(s: &LiveSession) -> String {
    let tokens = [s.input, s.output, s.cache_read, s.cache_write]
        .into_iter()
        .map(i128::from)
        .sum();
    let context = match s.context_tokens {
        None => "n/a".into(),
        Some(size) => {
            let size = rounded_number(size.into());
            match s.context_share {
                Some(share) => format!("{size} ({:.0}%)", share * 100.0),
                None => size,
            }
        }
    };
    format!(
        "{} · {} tokens · context {context}",
        cost(s),
        rounded_number(tokens)
    )
}

/// A session is named: a blank id is no id, as for every filter.
fn by_id(cli: &Cli) -> bool {
    cli.session.iter().any(|id| !id.trim().is_empty())
}

/// The flags that were given and do not apply.
fn ignored(cli: &Cli) -> Vec<String> {
    let by_id = by_id(cli);
    [
        ("--until", cli.until.is_some(), "the status is that of now"),
        (
            "--since",
            by_id && cli.since.is_some(),
            "--session names the session",
        ),
        (
            "--project",
            by_id && cli.project.is_some(),
            "--session names the session",
        ),
    ]
    .into_iter()
    .filter(|(_, given, _)| *given)
    .map(|(flag, _, why)| format!("{flag} is ignored: {why}"))
    .collect()
}

pub fn run(ctx: &Context, cli: &Cli, filters: &Filters, display: output::Display) -> Result<()> {
    if display.format == Format::Csv {
        bail!("status has no CSV: use --format json");
    }
    for note in ignored(cli) {
        eprintln!("warning: {note}");
    }
    let directory = match &cli.project {
        Some(dir) => dir.clone(),
        // A session that is named needs no directory.
        None if by_id(cli) => Default::default(),
        None => std::env::current_dir().context("cannot read the current directory")?,
    };
    let answer = api::status(ctx, filters, &directory).map_err(|e| anyhow!(e))?;
    match (&answer.data, display.format) {
        (session, Format::Json) => display.print_json(session)?,
        (Some(session), _) => println!("{}", line(session)),
        (None, _) => {}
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use agentlens_core::model::Source;
    use jiff::Timestamp;

    use super::*;

    fn session() -> LiveSession {
        LiveSession {
            source: Source::ClaudeCode,
            id: "s".into(),
            project: None,
            worktree: None,
            branch: None,
            model: None,
            started_at: None,
            last_event_at: Timestamp::UNIX_EPOCH,
            requests: 2,
            input: 1_000_000,
            output: 50_000,
            cache_read: 400_000,
            cache_write: 100_000,
            measured_usd: 1.5,
            estimated_usd: 0.0,
            unpriced_requests: 0,
            ai_credits: 0.0,
            context_tokens: Some(84_210),
            context_window: Some(200_000),
            context_share: Some(0.42105),
            running_subagents: None,
        }
    }

    #[test]
    fn the_line_has_cost_all_tokens_and_the_context_with_its_share() {
        assert_eq!(
            line(&session()),
            "$1.50 · 1.55 M tokens · context 84.21 k (42%)"
        );
    }

    #[test]
    fn a_cost_that_is_not_all_reported_has_a_tilde() {
        let mut s = session();
        s.estimated_usd = 0.25;
        assert_eq!(cost(&s), "~$1.75");
        s.estimated_usd = 0.0;
        s.unpriced_requests = 1;
        assert_eq!(cost(&s), "~$1.50");
    }

    #[test]
    fn what_is_unknown_is_not_zero() {
        let mut s = session();
        (s.requests, s.measured_usd) = (0, 0.0);
        (s.input, s.output, s.cache_read, s.cache_write) = (0, 0, 0, 0);
        (s.context_tokens, s.context_share) = (None, None);
        assert_eq!(line(&s), "n/a · 0 tokens · context n/a");
        s.context_tokens = Some(900);
        assert_eq!(line(&s), "n/a · 0 tokens · context 900");
    }
}
