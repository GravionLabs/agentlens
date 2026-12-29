//! How much of each budget the current day, week or month has used.
//!
//! A budget counts the requests made in its window, measured and estimated cost together, and keeps
//! both parts apart in the report: Claude Code reports no cost, so without the estimate its budgets
//! would stay empty.

use std::collections::BTreeMap;
use std::path::PathBuf;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::adapter::SessionFilter;
use crate::analyzers::cost::{self, Grouping};
use crate::budgets::{Budget, BudgetPer};
use crate::model::{SessionEvents, Source};
use crate::prices::PriceTable;

/// The share of a window that has to pass before its cost is projected.
const MIN_ELAPSED_SHARE: f64 = 0.05;

/// The relative distance at which a sum of costs still reaches a limit: ten requests of 0.1 USD add
/// up to a little less than 1 USD in floating point.
const ROUNDING: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BudgetState {
    /// Below `warn_at_percent`.
    Ok,
    /// At or above `warn_at_percent`, below the amount.
    Warning,
    /// At or above the amount.
    Exceeded,
    /// The window has requests and none of them has a price.
    Unknown,
}

impl BudgetState {
    /// The name in JSON and CSV.
    pub fn id(self) -> &'static str {
        match self {
            BudgetState::Ok => "ok",
            BudgetState::Warning => "warning",
            BudgetState::Exceeded => "exceeded",
            BudgetState::Unknown => "unknown",
        }
    }
}

/// One budget and what its current window `[since, until)` has used of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetUse {
    pub name: String,
    pub per: BudgetPer,
    pub amount_usd: f64,
    pub source: Option<Source>,
    pub project: Option<PathBuf>,
    pub warn_at_percent: f64,
    pub since: Timestamp,
    pub until: Timestamp,
    /// Requests made in the window.
    pub requests: u64,
    /// Cost the client reported.
    pub measured_usd: f64,
    /// Cost computed from the price table.
    pub estimated_usd: f64,
    /// Measured and estimated cost in percent of the amount: an estimate as soon as `estimated_usd`
    /// is above 0. `None` if the cost is unknown.
    pub used_percent: Option<f64>,
    /// The cost at the end of the window if it goes on as so far: always an estimate. `None` if the
    /// cost is unknown or less than 5 % of the window has passed.
    pub projected_usd: Option<f64>,
    pub state: BudgetState,
    /// Requests without a price: they are not in the cost.
    pub unpriced_requests: u64,
    /// Their models and how many requests each has.
    pub unpriced_models: BTreeMap<String, u64>,
    /// Premium requests (GitHub Copilot); a plan allowance, not money.
    pub premium_requests: f64,
    /// AI credits (GitHub Copilot CLI); their own unit, never added to the USD values.
    pub ai_credits: f64,
}

impl BudgetUse {
    /// The cost is known: a request has a price, or there was none to price.
    pub fn cost_known(&self) -> bool {
        self.state != BudgetState::Unknown
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BudgetReport {
    /// In the order of the file.
    pub budgets: Vec<BudgetUse>,
}

/// The window `[since, until)` a budget counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub since: Timestamp,
    pub until: Timestamp,
}

impl Window {
    /// The day, week (from Monday) or month of `tz` that `now` lies in. An error only at the end of
    /// the calendar.
    pub fn at(per: BudgetPer, now: Timestamp, tz: &TimeZone) -> Result<Window, String> {
        let today = now.to_zoned(tz.clone()).date();
        let bounds = || {
            let (first, next) = match per {
                BudgetPer::Day => (today, today.checked_add(1.day())?),
                BudgetPer::Week => {
                    let monday =
                        today.checked_sub(today.weekday().to_monday_zero_offset().days())?;
                    (monday, monday.checked_add(1.week())?)
                }
                BudgetPer::Month => {
                    let first = today.first_of_month();
                    (first, first.checked_add(1.month())?)
                }
            };
            Ok(Window {
                since: first_instant(first, tz)?,
                until: first_instant(next, tz)?,
            })
        };
        bounds().map_err(|e: jiff::Error| format!("no {} at {now}: {e}", per.id()))
    }

    /// The share of the window that has passed at `now` (0 to 1).
    fn elapsed_share(&self, now: Timestamp) -> f64 {
        let seconds = |until: Timestamp| self.since.duration_until(until).as_secs_f64();
        seconds(now) / seconds(self.until)
    }
}

/// The first instant of `date`, also where a change to summer time skips midnight.
fn first_instant(date: Date, tz: &TimeZone) -> Result<Timestamp, jiff::Error> {
    Ok(date.to_zoned(tz.clone())?.start_of_day()?.timestamp())
}

/// `value` is at or above `limit`, but for the rounding of a sum.
fn reaches(value: f64, limit: f64) -> bool {
    value >= limit * (1.0 - ROUNDING)
}

/// The state of a budget of `amount` with a known cost of `used`.
fn state(used: f64, amount: f64, warn_at_percent: f64) -> BudgetState {
    if reaches(used, amount) {
        BudgetState::Exceeded
    } else if reaches(used * 100.0 / amount, warn_at_percent) {
        BudgetState::Warning
    } else {
        BudgetState::Ok
    }
}

/// The cost at the end of the window if it goes on as in the part that has passed at `now`.
fn projection(used: f64, window: &Window, now: Timestamp) -> Option<f64> {
    let share = window.elapsed_share(now);
    (share >= MIN_ELAPSED_SHARE).then(|| used / share)
}

/// What `window` has used of `budget` at `now`. `sessions` are whole and may be more than the budget
/// covers: those of other sources, projects and times are left out.
pub fn analyze(
    budget: &Budget,
    window: &Window,
    sessions: &[SessionEvents],
    prices: &PriceTable,
    tz: &TimeZone,
    now: Timestamp,
) -> BudgetUse {
    let filter = SessionFilter {
        since: Some(window.since),
        until: Some(window.until),
        project: budget.project.clone(),
        session: Vec::new(),
    };
    let mut result = BudgetUse {
        name: budget.name.clone(),
        per: budget.per,
        amount_usd: budget.amount_usd,
        source: budget.source,
        project: budget.project.clone(),
        warn_at_percent: budget.warn_at_percent,
        since: window.since,
        until: window.until,
        requests: 0,
        measured_usd: 0.0,
        estimated_usd: 0.0,
        used_percent: None,
        projected_usd: None,
        state: BudgetState::Unknown,
        unpriced_requests: 0,
        unpriced_models: BTreeMap::new(),
        premium_requests: 0.0,
        ai_credits: 0.0,
    };
    let covered = sessions
        .iter()
        .filter(|se| budget.source.is_none_or(|s| s == se.session.source) && filter.matches(se));
    for se in covered {
        let report = cost::analyze_in(
            std::slice::from_ref(se),
            &filter.period(),
            prices,
            Grouping::Model,
            tz,
            now,
        );
        result.requests += report.total.requests;
        result.measured_usd += report.total.measured_usd;
        result.estimated_usd += report.total.estimated_usd;
        result.unpriced_requests += report.total.unpriced_requests;
        result.premium_requests += report.total.premium_requests;
        result.ai_credits += report.total.ai_credits;
        for (model, requests) in report.unpriced_models {
            *result.unpriced_models.entry(model).or_default() += requests;
        }
    }
    if result.requests == 0 || result.requests > result.unpriced_requests {
        let used = result.measured_usd + result.estimated_usd;
        result.used_percent = Some(used * 100.0 / budget.amount_usd);
        result.projected_usd = projection(used, window, now);
        result.state = state(used, budget.amount_usd, budget.warn_at_percent);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EventKind, Session, Usage};

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn bounds(per: BudgetPer, now: &str, tz: &str) -> (String, String) {
        let w = Window::at(per, at(now), &zone(tz)).unwrap();
        (w.since.to_string(), w.until.to_string())
    }

    fn pair(since: &str, until: &str) -> (String, String) {
        (since.into(), until.into())
    }

    #[test]
    fn a_window_is_the_day_the_week_from_monday_or_the_month_of_the_zone() {
        // Thursday 2026-10-01, 00:30 in Zurich, still September in UTC.
        let now = "2026-09-30T22:30:00Z";
        for (per, since, until) in [
            (
                BudgetPer::Day,
                "2026-09-30T22:00:00Z",
                "2026-10-01T22:00:00Z",
            ),
            (
                BudgetPer::Week,
                "2026-09-27T22:00:00Z",
                "2026-10-04T22:00:00Z",
            ),
            // Winter time starts within the month.
            (
                BudgetPer::Month,
                "2026-09-30T22:00:00Z",
                "2026-10-31T23:00:00Z",
            ),
        ] {
            assert_eq!(bounds(per, now, "Europe/Zurich"), pair(since, until));
        }
        assert_eq!(
            bounds(BudgetPer::Month, now, "UTC"),
            pair("2026-09-01T00:00:00Z", "2026-10-01T00:00:00Z")
        );
    }

    #[test]
    fn the_first_instant_of_a_window_is_in_it_and_its_end_is_in_the_next() {
        // 2026-10-05 is a Monday.
        let week = |now| bounds(BudgetPer::Week, now, "UTC");
        assert_eq!(
            week("2026-10-04T23:59:59.999Z"),
            pair("2026-09-28T00:00:00Z", "2026-10-05T00:00:00Z")
        );
        assert_eq!(
            week("2026-10-05T00:00:00Z"),
            pair("2026-10-05T00:00:00Z", "2026-10-12T00:00:00Z")
        );
        assert_eq!(
            bounds(BudgetPer::Month, "2026-12-31T23:00:00Z", "UTC"),
            pair("2026-12-01T00:00:00Z", "2027-01-01T00:00:00Z")
        );
    }

    #[test]
    fn a_day_has_23_or_25_hours_when_the_clock_changes() {
        for (now, since, until, hours) in [
            (
                "2026-03-29T12:00:00Z",
                "2026-03-28T23:00:00Z",
                "2026-03-29T22:00:00Z",
                23,
            ),
            (
                "2026-10-25T12:00:00Z",
                "2026-10-24T22:00:00Z",
                "2026-10-25T23:00:00Z",
                25,
            ),
        ] {
            assert_eq!(
                bounds(BudgetPer::Day, now, "Europe/Zurich"),
                pair(since, until)
            );
            assert_eq!(at(since).duration_until(at(until)).as_hours(), hours);
        }
    }

    #[test]
    fn a_day_without_midnight_starts_at_its_first_instant() {
        // Summer time in Santiago starts at midnight: 2026-09-06 begins at 01:00 (-03:00).
        assert_eq!(
            bounds(BudgetPer::Day, "2026-09-06T12:00:00Z", "America/Santiago"),
            pair("2026-09-06T04:00:00Z", "2026-09-07T03:00:00Z")
        );
    }

    #[test]
    fn the_state_changes_at_the_limits() {
        for (used, expected) in [
            (0.0, BudgetState::Ok),
            (6.99, BudgetState::Ok),
            (7.0, BudgetState::Warning),
            (9.99, BudgetState::Warning),
            (10.0, BudgetState::Exceeded),
            (12.0, BudgetState::Exceeded),
        ] {
            assert_eq!(state(used, 10.0, 70.0), expected, "{used}");
        }
    }

    #[test]
    fn a_warning_at_100_percent_is_never_shown() {
        assert_eq!(state(9.99, 10.0, 100.0), BudgetState::Ok);
        assert_eq!(state(10.0, 10.0, 100.0), BudgetState::Exceeded);
    }

    #[test]
    fn the_projection_starts_when_5_percent_of_the_window_have_passed() {
        let day = Window {
            since: at("2026-10-02T00:00:00Z"),
            until: at("2026-10-03T00:00:00Z"),
        };
        // 5 % of a day are 72 minutes.
        assert_eq!(projection(1.0, &day, at("2026-10-02T01:11:59Z")), None);
        assert_eq!(
            projection(1.0, &day, at("2026-10-02T01:12:00Z")),
            Some(20.0)
        );
        assert_eq!(
            projection(3.0, &day, at("2026-10-02T06:00:00Z")),
            Some(12.0)
        );
        assert_eq!(projection(0.0, &day, at("2026-10-02T06:00:00Z")), Some(0.0));
    }

    #[test]
    fn the_projection_of_a_short_day_uses_its_real_length() {
        let day = Window::at(
            BudgetPer::Day,
            at("2026-03-29T12:00:00Z"),
            &zone("Europe/Zurich"),
        )
        .unwrap();
        // 11.5 of 23 hours.
        assert_eq!(projection(2.0, &day, at("2026-03-29T10:30:00Z")), Some(4.0));
    }

    /// A session in `/work/demo` with one request per `(time, model, reported cost)`.
    fn session(source: Source, requests: &[(&str, &str, Option<f64>)]) -> SessionEvents {
        let mut session = Session::new("s", source);
        session.project_dir = Some("/work/demo".into());
        let mut se = SessionEvents::new(session);
        for (time, model, cost_usd) in requests {
            se.push(
                Some(at(time)),
                EventKind::Usage(Usage {
                    model: Some((*model).into()),
                    input: 1_000_000,
                    cost_usd: *cost_usd,
                    ..Usage::default()
                }),
            );
        }
        se
    }

    fn budget(amount_usd: f64) -> Budget {
        Budget {
            name: "day".into(),
            amount_usd,
            per: BudgetPer::Day,
            source: None,
            project: None,
            warn_at_percent: 80.0,
        }
    }

    /// The use of `budget` on 2026-10-02 (UTC) at noon.
    fn used(budget: &Budget, sessions: &[SessionEvents]) -> BudgetUse {
        let now = at("2026-10-02T12:00:00Z");
        let window = Window::at(budget.per, now, &TimeZone::UTC).unwrap();
        let prices = PriceTable::parse(r#"{"priced": {"input": 2, "output": 0}}"#).unwrap();
        analyze(budget, &window, sessions, &prices, &TimeZone::UTC, now)
    }

    #[test]
    fn measured_and_estimated_cost_count_together_and_stay_apart() {
        let se = session(
            Source::OpenCode,
            &[
                ("2026-10-02T08:00:00Z", "priced", None),
                ("2026-10-02T09:00:00Z", "priced", Some(6.0)),
                ("2026-10-02T10:00:00Z", "mystery", None),
            ],
        );
        let u = used(&budget(10.0), &[se]);
        assert_eq!((u.measured_usd, u.estimated_usd), (6.0, 2.0));
        assert_eq!(u.used_percent, Some(80.0));
        assert_eq!(u.projected_usd, Some(16.0));
        assert_eq!(u.state, BudgetState::Warning);
        assert_eq!((u.requests, u.unpriced_requests), (3, 1));
        assert_eq!(u.unpriced_models, BTreeMap::from([("mystery".into(), 1)]));
    }

    #[test]
    fn costs_that_add_up_to_the_amount_exceed_it_despite_rounding() {
        let requests = [("2026-10-02T08:00:00Z", "priced", Some(0.1)); 10];
        let u = used(&budget(1.0), &[session(Source::OpenCode, &requests)]);
        assert!(u.measured_usd < 1.0, "the sum is rounded down");
        assert_eq!(u.state, BudgetState::Exceeded);
    }

    #[test]
    fn requests_without_any_price_make_the_state_unknown() {
        let se = session(
            Source::ClaudeCode,
            &[("2026-10-02T08:00:00Z", "mystery", None)],
        );
        // The same model in a second session adds up.
        let u = used(&budget(10.0), &[se.clone(), se]);
        assert_eq!(u.state, BudgetState::Unknown);
        assert_eq!((u.used_percent, u.projected_usd), (None, None));
        assert_eq!(u.unpriced_models, BTreeMap::from([("mystery".into(), 2)]));
    }

    #[test]
    fn a_window_without_requests_has_used_nothing() {
        let u = used(&budget(10.0), &[]);
        assert_eq!(u.state, BudgetState::Ok);
        assert_eq!((u.used_percent, u.projected_usd), (Some(0.0), Some(0.0)));
    }

    #[test]
    fn a_budget_counts_only_its_source_and_project() {
        let request = [("2026-10-02T08:00:00Z", "priced", None)];
        let claude = session(Source::ClaudeCode, &request);
        let opencode = session(Source::OpenCode, &request);
        let mut elsewhere = session(Source::ClaudeCode, &request);
        elsewhere.session.project_dir = Some("/work/other".into());
        let mut no_directory = session(Source::ClaudeCode, &request);
        no_directory.session.project_dir = None;
        let sessions = [claude, opencode, elsewhere, no_directory];
        let requests = |source, project: Option<&str>| {
            let b = Budget {
                source,
                project: project.map(Into::into),
                ..budget(10.0)
            };
            used(&b, &sessions).requests
        };
        assert_eq!(requests(None, None), 4);
        assert_eq!(requests(Some(Source::ClaudeCode), None), 3);
        // The session without a directory passes, as with `--project`.
        assert_eq!(requests(None, Some("/work/demo")), 3);
        assert_eq!(requests(Some(Source::ClaudeCode), Some("/work/demo")), 2);
    }
}
