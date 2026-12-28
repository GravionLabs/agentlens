//! What the sessions cost.
//!
//! A period counts the requests made in it (ADR 0014). What only a whole session has (duration, peak
//! context, commits, pull requests and the cost per result) belongs to the period in which it ends.
//!
//! Cost reported by the client is measured; cost computed from the price table
//! is estimated; requests of models without a price are counted as unpriced and
//! never contribute zero dollars silently.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::adapter::Period;
use crate::model::{DeliveredKind, EventKind, SessionEvents, Source};
use crate::prices::{PriceTable, RequestCost};
use crate::zone;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostRow {
    pub key: String,
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Cost the client reported.
    pub measured_usd: f64,
    /// Cost computed from the price table.
    pub estimated_usd: f64,
    pub unpriced_requests: u64,
    /// Premium requests (GitHub Copilot); a plan allowance, not money.
    pub premium_requests: f64,
    /// AI credits (GitHub Copilot CLI), measured; their own unit, never added to the USD values.
    #[serde(default)]
    pub ai_credits: f64,
    /// How the issue of the row was found; only grouped by issue. With sessions of several
    /// sources, the weakest of them (`commit` before `branch`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_source: Option<IssueSource>,
    /// Commits of the sessions of the row that end in the period ([`session_outcome`], summed);
    /// `None` when none of them comes from a source that records them, and always for the groupings
    /// by model and by day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commits: Option<u64>,
    /// Pull requests of the sessions of the row; `None` as `commits`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_requests: Option<u64>,
    /// Whether every session that delivered something had it recorded by the client. Otherwise the
    /// counts come from tool calls and are a lower bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_measured: Option<bool>,
    /// Sessions from sources without the data were left out of `commits` and `pull_requests`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outcome_partial: bool,
    /// The whole cost of the sessions that end in the period, per commit: not the cost of the row
    /// when a session reaches beyond the period. `None` when there is no commit or no request has a
    /// price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_per_commit: Option<f64>,
    /// As `usd_per_commit`, per pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_per_pull_request: Option<f64>,
    /// A part of the cost behind `usd_per_commit` and `usd_per_pull_request` is estimated.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outcome_cost_estimated: bool,
    /// Models of the row whose computed cost used the price of another version, each with the key
    /// of that price ([`PriceTable::lookup_match`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub priced_as: BTreeMap<String, String>,
}

/// `usd` divided by `count`: unknown when nothing was delivered or the cost is unknown.
fn per_result(usd: f64, count: Option<u64>, cost_known: bool) -> Option<f64> {
    count
        .filter(|c| *c > 0 && cost_known)
        .map(|c| usd / c as f64)
}

/// What whole sessions cost, whatever the period: the dividend of the cost per result.
#[derive(Debug, Clone, Copy, Default)]
struct WholeCost {
    measured_usd: f64,
    estimated_usd: f64,
    /// At least one request has a price.
    known: bool,
}

impl WholeCost {
    fn add(&mut self, request: Option<&RequestCost>) {
        let Some(c) = request else { return };
        self.known = true;
        if c.measured {
            self.measured_usd += c.usd;
        } else {
            self.estimated_usd += c.usd;
        }
    }

    fn merge(&mut self, other: &WholeCost) {
        self.measured_usd += other.measured_usd;
        self.estimated_usd += other.estimated_usd;
        self.known |= other.known;
    }

    fn per(&self, count: Option<u64>) -> Option<f64> {
        per_result(self.measured_usd + self.estimated_usd, count, self.known)
    }
}

/// The commits and pull requests summed over the sessions of one row that end in the
/// period, and their whole cost.
#[derive(Debug, Clone, Copy)]
struct OutcomeSum {
    supported: u64,
    unsupported: u64,
    commits: u64,
    pull_requests: u64,
    /// Sessions that delivered something, and whether all of them were measured.
    delivering: u64,
    all_measured: bool,
    cost: WholeCost,
}

impl Default for OutcomeSum {
    fn default() -> Self {
        OutcomeSum {
            supported: 0,
            unsupported: 0,
            commits: 0,
            pull_requests: 0,
            delivering: 0,
            all_measured: true,
            cost: WholeCost::default(),
        }
    }
}

impl OutcomeSum {
    fn add_session(&mut self, outcome: Option<SessionOutcome>) {
        let Some(o) = outcome else {
            self.unsupported += 1;
            return;
        };
        self.supported += 1;
        self.commits += o.commits;
        self.pull_requests += o.pull_requests;
        if o.commits + o.pull_requests > 0 {
            self.delivering += 1;
            self.all_measured &= o.measured;
        }
    }

    fn merge(&mut self, other: &OutcomeSum) {
        self.supported += other.supported;
        self.unsupported += other.unsupported;
        self.commits += other.commits;
        self.pull_requests += other.pull_requests;
        self.delivering += other.delivering;
        self.all_measured &= other.all_measured;
        self.cost.merge(&other.cost);
    }

    /// Writes the sums and the two quotients into the row.
    fn apply(&self, row: &mut CostRow) {
        if self.supported == 0 {
            return;
        }
        row.commits = Some(self.commits);
        row.pull_requests = Some(self.pull_requests);
        row.outcome_measured = Some(self.delivering > 0 && self.all_measured);
        row.outcome_partial = self.unsupported > 0;
        row.usd_per_commit = self.cost.per(row.commits);
        row.usd_per_pull_request = self.cost.per(row.pull_requests);
        row.outcome_cost_estimated = self.cost.estimated_usd > 0.0
            && (row.usd_per_commit.is_some() || row.usd_per_pull_request.is_some());
    }
}

impl CostRow {
    fn new(key: &str) -> CostRow {
        CostRow {
            key: key.to_owned(),
            ..CostRow::default()
        }
    }

    pub fn total_usd(&self) -> f64 {
        self.measured_usd + self.estimated_usd
    }

    /// At least one request has a price: the cost is known, not zero by default.
    pub fn cost_known(&self) -> bool {
        self.requests > self.unpriced_requests
    }

    /// The cost per result is an estimate: a part of the cost is estimated, or the counts come
    /// from tool calls.
    pub fn outcome_estimated(&self) -> bool {
        self.outcome_cost_estimated || self.outcome_measured != Some(true)
    }

    fn add(&mut self, other: &CostRow) {
        self.requests += other.requests;
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.measured_usd += other.measured_usd;
        self.estimated_usd += other.estimated_usd;
        self.unpriced_requests += other.unpriced_requests;
        self.premium_requests += other.premium_requests;
        self.ai_credits += other.ai_credits;
        self.priced_as.extend(other.priced_as.clone());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostReport {
    /// Sorted by total cost, largest first; unpriced-only rows last. Grouped by day: one row per day,
    /// oldest first, with [`NO_DATE`] last.
    pub rows: Vec<CostRow>,
    pub total: CostRow,
    /// Models with unpriced requests and how many.
    pub unpriced_models: BTreeMap<String, u64>,
    /// Models whose computed cost used the price of another version.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub priced_as_models: BTreeMap<String, PricedAs>,
    /// One row per session; only filled when grouped by session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<SessionCost>,
    /// How the requests without a time of their own were counted; only grouped by day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undated: Option<Undated>,
}

/// The requests of the period that have no timestamp of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undated {
    /// Requests counted on the day of their session (its end, or its start).
    pub requests_dated_by_session: u64,
    /// Sessions without any time that have such requests.
    pub sessions_without_time: u64,
    /// Their requests: in the [`NO_DATE`] row.
    pub requests_without_date: u64,
}

/// The price another version's model was computed with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PricedAs {
    /// The key of the price table that matched.
    pub priced_as: String,
    /// Requests with a computed cost; one with a reported cost does not count.
    pub requests: u64,
}

fn yes() -> bool {
    true
}

/// What the requests of one session in the period cost. `duration_ms`, `peak_context`, `commits`,
/// `pull_requests` and the cost per result are those of the whole session; a table or CSV shows them
/// as not available when the session does not end in the period (`ended_in_period`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionCost {
    pub source: Source,
    pub session: String,
    pub project: Option<PathBuf>,
    pub started_at: Option<Timestamp>,
    pub duration_ms: Option<u64>,
    /// `#123` as `--by issue` resolves it ([`session_issue`]).
    pub issue: Option<String>,
    /// How `issue` was found.
    pub issue_source: Option<IssueSource>,
    pub models: Vec<String>,
    pub requests: u64,
    /// Requests of the main agent (not made by subagents).
    pub main_requests: u64,
    /// Largest `input + cache_read + cache_write` of a main-agent request of the whole session.
    pub peak_context: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    /// Cost the client reported.
    pub measured_usd: f64,
    /// Cost computed from the price table.
    pub estimated_usd: f64,
    pub unpriced_requests: u64,
    /// Cost of the requests made by subagents (measured and estimated).
    pub subagent_usd: f64,
    /// AI credits (GitHub Copilot CLI), measured; their own unit, never added to the USD values.
    #[serde(default)]
    pub ai_credits: f64,
    /// Commits the session made ([`session_outcome`]); `None` for a source that does not record
    /// them (never 0).
    #[serde(default)]
    pub commits: Option<u64>,
    /// Pull requests the session opened; `None` as `commits`.
    #[serde(default)]
    pub pull_requests: Option<u64>,
    /// Whether `commits` and `pull_requests` were recorded by the client. Otherwise they come from
    /// tool calls and are a lower bound.
    #[serde(default)]
    pub outcome_measured: bool,
    /// The cost of the whole session per commit; `None` when there is no commit or the cost is
    /// unknown.
    #[serde(default)]
    pub usd_per_commit: Option<f64>,
    /// As `usd_per_commit`, per pull request.
    #[serde(default)]
    pub usd_per_pull_request: Option<f64>,
    /// As [`CostRow::outcome_cost_estimated`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outcome_cost_estimated: bool,
    /// Whether the session ends in the period, so that its session-level figures belong to it.
    #[serde(default = "yes")]
    pub ended_in_period: bool,
    /// As [`CostRow::priced_as`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub priced_as: BTreeMap<String, String>,
}

/// What a session delivered: its commits and pull requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionOutcome {
    pub commits: u64,
    pub pull_requests: u64,
    /// The client recorded them (Copilot CLI's store). Otherwise they were read from the tool calls
    /// that ran `git commit` or `gh pr create` without failing: a lower bound.
    pub measured: bool,
}

/// The commits and pull requests of a session; `None` for a source that does not record them
/// (VS Code Copilot, OpenTelemetry), so that "unknown" is never shown as 0.
pub fn session_outcome(se: &SessionEvents) -> Option<SessionOutcome> {
    if !matches!(
        se.session.source,
        Source::ClaudeCode | Source::OpenCode | Source::CopilotCli
    ) {
        return None;
    }
    let (mut commits, mut pull_requests, mut all_measured, mut any) = (0, 0, true, false);
    for e in &se.events {
        if let EventKind::Delivered { kind, measured } = e.kind {
            any = true;
            all_measured &= measured;
            match kind {
                DeliveredKind::Commit => commits += 1,
                DeliveredKind::PullRequest => pull_requests += 1,
            }
        }
    }
    Some(SessionOutcome {
        commits,
        pull_requests,
        measured: any && all_measured,
    })
}

impl SessionCost {
    pub fn total_usd(&self) -> f64 {
        self.measured_usd + self.estimated_usd
    }

    /// At least one request in the period has a price. Otherwise the cost is unknown, not zero.
    pub fn cost_known(&self) -> bool {
        self.requests > self.unpriced_requests
    }

    /// The cost per result is an estimate: a part of the cost is estimated, or the counts come
    /// from tool calls.
    pub fn outcome_estimated(&self) -> bool {
        self.outcome_cost_estimated || !self.outcome_measured
    }

    /// The part of the cost that subagents caused (0 to 1); `None` if the cost is unknown or zero.
    pub fn subagent_share(&self) -> Option<f64> {
        (self.cost_known() && self.total_usd() > 0.0).then(|| self.subagent_usd / self.total_usd())
    }
}

/// What the cost is grouped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Grouping {
    Model,
    Project,
    Branch,
    Issue,
    Session,
    /// The day of each request, in the zone of the analysis. No property of a session.
    Day,
}

pub const NO_DATE: &str = "(no date)";
pub const NO_PROJECT: &str = "(no project)";
pub const NO_BRANCH: &str = "(no branch)";
pub const UNASSIGNED: &str = "(unassigned)";

/// Where the issue number of a session comes from, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueSource {
    /// The branch name ([`issue_number`]).
    Branch,
    /// The message of a `git commit -m` the session ran ([`crate::commit::commit_issue`]).
    Commit,
}

/// The issue a session worked on: from the branch name, else from the first commit message of
/// the session that refers to an issue.
pub fn session_issue(se: &SessionEvents) -> Option<(u32, IssueSource)> {
    if let Some(n) = se.session.branch.as_deref().and_then(issue_number) {
        return Some((n, IssueSource::Branch));
    }
    se.events.iter().find_map(|e| match e.kind {
        EventKind::CommitIssue { issue } => Some((issue, IssueSource::Commit)),
        _ => None,
    })
}

/// The issue number a branch name refers to, if any.
///
/// A number of 2 to 6 digits counts if it starts a `/` segment (`feat/123-title`,
/// `123-title`) or follows `issue`, `issues` or `gh` (`issue-123`). A four-digit
/// year followed by a two-digit month or day is a date, not an issue.
pub fn issue_number(branch: &str) -> Option<u32> {
    for segment in branch.split('/') {
        let tokens: Vec<&str> = segment.split(['-', '_']).collect();
        for (i, token) in tokens.iter().enumerate() {
            let is_number =
                (2..=6).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_digit());
            if !is_number {
                continue;
            }
            let after_keyword = i > 0
                && matches!(
                    tokens[i - 1].to_lowercase().as_str(),
                    "issue" | "issues" | "gh"
                );
            if i != 0 && !after_keyword {
                continue;
            }
            let date = token.len() == 4
                && (token.starts_with("19") || token.starts_with("20"))
                && tokens
                    .get(i + 1)
                    .is_some_and(|n| n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit()));
            if !date {
                return token.parse().ok();
            }
        }
    }
    None
}

/// The key of the row a session belongs to; `None` when grouped by model or day, where each request
/// has its own.
pub(crate) fn group_key(se: &SessionEvents, group: Grouping) -> Option<String> {
    match group {
        Grouping::Model | Grouping::Day => None,
        Grouping::Project => Some(
            se.session
                .project_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| NO_PROJECT.into()),
        ),
        Grouping::Branch => Some(
            se.session
                .branch
                .clone()
                .unwrap_or_else(|| NO_BRANCH.into()),
        ),
        Grouping::Session => Some(se.session.id.clone()),
        Grouping::Issue => Some(
            session_issue(se)
                .map(|(n, _)| format!("#{n}"))
                .unwrap_or_else(|| UNASSIGNED.into()),
        ),
    }
}

/// Cost per model of all requests of the sessions.
pub fn by_model(sessions: &[SessionEvents], prices: &PriceTable) -> CostReport {
    analyze(sessions, &Period::default(), prices, Grouping::Model)
}

/// Cost of the requests in `period`, grouped by model, project, branch, issue, session or day.
/// `sessions` are whole: the figures of a session that ends in the period need its earlier requests
/// too. Days are those of UTC ([`analyze_in`] takes a zone).
pub fn analyze(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
    group: Grouping,
) -> CostReport {
    analyze_in(
        sessions,
        period,
        prices,
        group,
        &TimeZone::UTC,
        Timestamp::now(),
    )
}

/// [`analyze`] with the days of the grouping by day counted in `tz`. A period without `until` has
/// its last day at `now`.
pub fn analyze_in(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
    group: Grouping,
    tz: &TimeZone,
    now: Timestamp,
) -> CostReport {
    let mut rows: BTreeMap<String, CostRow> = BTreeMap::new();
    let mut unpriced: BTreeMap<String, u64> = BTreeMap::new();
    let mut priced_as: BTreeMap<String, PricedAs> = BTreeMap::new();
    let mut per_session: Vec<SessionCost> = Vec::new();
    let mut outcomes: BTreeMap<String, OutcomeSum> = BTreeMap::new();
    let mut undated = Undated::default();
    for se in sessions {
        let session_time = se.session.ended_at.or(se.session.started_at);
        let mut without_date = 0;
        let ended = period.ends_in(&se.session);
        let mut whole = WholeCost::default();
        let mut sc = (group == Grouping::Session).then(|| session_cost(se, ended));
        let mut models: BTreeSet<String> = BTreeSet::new();
        let key = group_key(se, group);
        let issue_source = (group == Grouping::Issue)
            .then(|| session_issue(se).map(|(_, source)| source))
            .flatten();
        for e in &se.events {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let model = u
                .model
                .clone()
                .or_else(|| se.session.model.clone())
                .unwrap_or_else(|| "unknown".into());
            let mut usage = u.clone();
            usage.model = Some(model.clone());
            let cost = prices.cost(&usage);
            if let Some(sc) = sc.as_mut() {
                whole.add(cost.as_ref());
                if !u.subagent {
                    sc.peak_context = sc.peak_context.max(u.total_input());
                }
            }
            let counted = period.counts(&se.session, e);
            let ended_key = key.as_ref().filter(|_| ended);
            if let Some(key) = ended_key {
                let outcome = outcomes.entry(key.clone()).or_default();
                outcome.cost.add(cost.as_ref());
            }
            // A session that ends in the period has a row for its results, also when it made no
            // request in the period.
            if !counted && ended_key.is_none() {
                continue;
            }
            let row_key = match group {
                Grouping::Day => {
                    e.at.or(session_time)
                        .map_or_else(|| NO_DATE.into(), |at| zone::day(at, tz))
                }
                _ => key.clone().unwrap_or_else(|| model.clone()),
            };
            let row = rows
                .entry(row_key)
                .or_insert_with_key(|key| CostRow::new(key));
            row.issue_source = row.issue_source.max(issue_source);
            if !counted {
                continue;
            }
            row.requests += 1;
            if e.at.is_none() {
                match session_time {
                    Some(_) => undated.requests_dated_by_session += 1,
                    None => without_date += 1,
                }
            }
            row.input += u.input;
            row.output += u.output;
            row.cache_read += u.cache_read;
            row.cache_write += u.cache_write;
            row.premium_requests += u.premium_requests.unwrap_or(0.0);
            row.ai_credits += u.ai_credits.unwrap_or(0.0);
            // Only a computed cost came from the table: a reported one is never marked.
            let other_version = cost
                .filter(|c| !c.measured)
                .and_then(|_| prices.lookup_match(&model))
                .filter(|m| m.other_version)
                .map(|m| m.key.to_owned());
            if let Some(as_key) = &other_version {
                row.priced_as.insert(model.clone(), as_key.clone());
                priced_as
                    .entry(model.clone())
                    .or_insert_with(|| PricedAs {
                        priced_as: as_key.clone(),
                        requests: 0,
                    })
                    .requests += 1;
            }
            match &cost {
                Some(c) if c.measured => row.measured_usd += c.usd,
                Some(c) => row.estimated_usd += c.usd,
                None => {
                    row.unpriced_requests += 1;
                    *unpriced.entry(model.clone()).or_default() += 1;
                }
            }
            if let Some(sc) = sc.as_mut() {
                if let Some(as_key) = other_version {
                    sc.priced_as.insert(model.clone(), as_key);
                }
                models.insert(model);
                sc.requests += 1;
                sc.input += u.input;
                sc.output += u.output;
                sc.cache_read += u.cache_read;
                sc.cache_write += u.cache_write;
                sc.ai_credits += u.ai_credits.unwrap_or(0.0);
                if !u.subagent {
                    sc.main_requests += 1;
                }
                match cost {
                    Some(c) => {
                        if c.measured {
                            sc.measured_usd += c.usd;
                        } else {
                            sc.estimated_usd += c.usd;
                        }
                        if u.subagent {
                            sc.subagent_usd += c.usd;
                        }
                    }
                    None => sc.unpriced_requests += 1,
                }
            }
        }
        undated.requests_without_date += without_date;
        undated.sessions_without_time += u64::from(without_date > 0);
        // A session delivers once, whatever models it used: the grouping by model has no outcome.
        if let Some(key) = key.filter(|k| ended && rows.contains_key(k)) {
            outcomes
                .entry(key)
                .or_default()
                .add_session(session_outcome(se));
        }
        if let Some(mut sc) = sc {
            sc.usd_per_commit = whole.per(sc.commits);
            sc.usd_per_pull_request = whole.per(sc.pull_requests);
            sc.outcome_cost_estimated = whole.estimated_usd > 0.0
                && (sc.usd_per_commit.is_some() || sc.usd_per_pull_request.is_some());
            sc.models = models.into_iter().collect();
            per_session.push(sc);
        }
    }
    per_session.sort_by(|a, b| {
        b.cost_known()
            .cmp(&a.cost_known())
            .then_with(|| {
                b.total_usd()
                    .partial_cmp(&a.total_usd())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.session.cmp(&b.session))
    });
    let mut total = CostRow::new("total");
    let mut total_outcome = OutcomeSum::default();
    for (key, r) in &mut rows {
        total.add(r);
        if let Some(o) = outcomes.get(key) {
            o.apply(r);
            total_outcome.merge(o);
        }
    }
    total_outcome.apply(&mut total);
    let rows = if group == Grouping::Day {
        in_day_order(rows, period, tz, now)
    } else {
        let mut rows: Vec<CostRow> = rows.into_values().collect();
        rows.sort_by(|a, b| {
            b.total_usd()
                .partial_cmp(&a.total_usd())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.key.cmp(&b.key))
        });
        rows
    };
    CostReport {
        rows,
        total,
        unpriced_models: unpriced,
        priced_as_models: priced_as,
        sessions: per_session,
        undated: (group == Grouping::Day).then_some(undated),
    }
}

/// The day rows, oldest first, with a row of zeros for every day of the period without a request:
/// from `since` (else the first day with a request) to the last instant before `until` (else `now`).
/// Without a request there is no row. [`NO_DATE`] comes last.
fn in_day_order(
    mut rows: BTreeMap<String, CostRow>,
    period: &Period,
    tz: &TimeZone,
    now: Timestamp,
) -> Vec<CostRow> {
    if rows.is_empty() {
        return Vec::new();
    }
    let no_date = rows.remove(NO_DATE);
    let date = |at: Timestamp| zone::day(at, tz).parse::<Date>().ok();
    let first = period.since.and_then(date).or_else(|| {
        let key = rows.keys().next()?;
        key.parse().ok()
    });
    // `until` is exclusive: a period that ends at midnight does not have the day that starts there.
    let last = period
        .until
        .map_or(Some(now), |until| {
            until.checked_sub(SignedDuration::from_nanos(1)).ok()
        })
        .and_then(date);
    if let (Some(mut day), Some(last)) = (first, last) {
        while day <= last {
            let key = day.to_string();
            rows.entry(key).or_insert_with_key(|key| CostRow::new(key));
            let Ok(next) = day.tomorrow() else { break };
            day = next;
        }
    }
    rows.into_values().chain(no_date).collect()
}

fn session_cost(se: &SessionEvents, ended_in_period: bool) -> SessionCost {
    let s = &se.session;
    let issue = session_issue(se);
    let outcome = session_outcome(se);
    SessionCost {
        source: s.source,
        session: s.id.clone(),
        project: s.project_dir.clone(),
        started_at: s.started_at,
        duration_ms: match (s.started_at, s.ended_at) {
            (Some(a), Some(b)) => u64::try_from(b.as_millisecond() - a.as_millisecond()).ok(),
            _ => None,
        },
        issue: issue.map(|(n, _)| format!("#{n}")),
        issue_source: issue.map(|(_, source)| source),
        models: Vec::new(),
        requests: 0,
        main_requests: 0,
        peak_context: 0,
        input: 0,
        cache_read: 0,
        cache_write: 0,
        output: 0,
        measured_usd: 0.0,
        estimated_usd: 0.0,
        unpriced_requests: 0,
        subagent_usd: 0.0,
        ai_credits: 0.0,
        commits: outcome.map(|o| o.commits),
        pull_requests: outcome.map(|o| o.pull_requests),
        outcome_measured: outcome.is_some_and(|o| o.measured),
        usd_per_commit: None,
        usd_per_pull_request: None,
        outcome_cost_estimated: false,
        ended_in_period,
        priced_as: BTreeMap::new(),
    }
}

/// Actual cost of one model next to what the same tokens would cost with another model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WhatIfRow {
    pub model: String,
    /// Requests that went into the comparison.
    pub requests: u64,
    pub actual_usd: f64,
    pub what_if_usd: f64,
    /// Requests left out: no actual price or no price for the what-if model.
    pub excluded_requests: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatIfReport {
    /// The model whose prices were applied.
    pub target: String,
    /// Sorted by actual cost, largest first.
    pub rows: Vec<WhatIfRow>,
    pub total: WhatIfRow,
}

/// Recomputes the usage of the requests in `period` with the prices of `target`. The caller checks that
/// `target` has a price; without one every request is excluded.
pub fn what_if(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
    target: &str,
) -> WhatIfReport {
    let mut rows: BTreeMap<String, WhatIfRow> = BTreeMap::new();
    for se in sessions {
        for e in se.events.iter().filter(|e| period.counts(&se.session, e)) {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let model = u
                .model
                .clone()
                .or_else(|| se.session.model.clone())
                .unwrap_or_else(|| "unknown".into());
            let row = rows.entry(model.clone()).or_insert_with(|| WhatIfRow {
                model: model.clone(),
                ..WhatIfRow::default()
            });
            let mut usage = u.clone();
            usage.model = Some(model);
            match (prices.cost(&usage), prices.compute(target, &usage)) {
                (Some(actual), Some(alt)) => {
                    row.requests += 1;
                    row.actual_usd += actual.usd;
                    row.what_if_usd += alt;
                }
                _ => row.excluded_requests += 1,
            }
        }
    }
    let mut total = WhatIfRow {
        model: "total".into(),
        ..WhatIfRow::default()
    };
    for r in rows.values() {
        total.requests += r.requests;
        total.actual_usd += r.actual_usd;
        total.what_if_usd += r.what_if_usd;
        total.excluded_requests += r.excluded_requests;
    }
    let mut rows: Vec<WhatIfRow> = rows.into_values().collect();
    rows.sort_by(|a, b| {
        b.actual_usd
            .partial_cmp(&a.actual_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.model.cmp(&b.model))
    });
    WhatIfReport {
        target: target.to_owned(),
        rows,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Session, Source, Usage};

    fn usage(model: Option<&str>, input: u64, output: u64, cost: Option<f64>) -> EventKind {
        EventKind::Usage(Usage {
            model: model.map(Into::into),
            input,
            output,
            cost_usd: cost,
            premium_requests: Some(1.0),
            ..Usage::default()
        })
    }

    fn session(kinds: Vec<EventKind>) -> SessionEvents {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        for k in kinds {
            se.push(None, k);
        }
        se
    }

    #[test]
    fn cost_is_split_into_measured_estimated_and_unpriced() {
        let se = session(vec![
            usage(Some("claude-sonnet-5-5"), 1_000_000, 100_000, None), // 2.0 + 1.0 estimated
            usage(Some("claude-sonnet-5-5"), 1_000_000, 0, Some(0.25)), // measured
            usage(Some("mystery"), 10, 10, None),
            usage(Some("free-model"), 10, 10, Some(0.0)), // reported zero is a price
        ]);
        let r = by_model(&[se], &PriceTable::bundled());
        let sonnet = r
            .rows
            .iter()
            .find(|x| x.key == "claude-sonnet-5-5")
            .unwrap();
        assert_eq!(sonnet.requests, 2);
        assert!((sonnet.estimated_usd - 3.0).abs() < 1e-9);
        assert!((sonnet.measured_usd - 0.25).abs() < 1e-9);
        assert_eq!(r.unpriced_models.get("mystery"), Some(&1));
        assert!(!r.unpriced_models.contains_key("free-model"));
        assert!((r.total.total_usd() - 3.25).abs() < 1e-9);
        assert_eq!(r.total.unpriced_requests, 1);
        assert_eq!(r.total.requests, 4);
        assert_eq!(r.total.premium_requests, 4.0);
        assert_eq!(r.rows[0].key, "claude-sonnet-5-5", "sorted by cost");
    }

    #[test]
    fn ai_credits_are_summed_apart_from_usd_and_a_request_without_a_price_stays_unpriced() {
        let credits = |model: &str, c: Option<f64>| {
            EventKind::Usage(Usage {
                model: Some(model.into()),
                input: 10,
                ai_credits: c,
                ..Usage::default()
            })
        };
        let se = session(vec![
            credits("mystery", Some(0.25)),
            credits("mystery", Some(0.5)),
            credits("mystery", None),
            credits("other", Some(1.0)),
        ]);
        let r = analyze(
            &[se],
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Model,
        );
        let mystery = r.rows.iter().find(|x| x.key == "mystery").unwrap();
        assert!((mystery.ai_credits - 0.75).abs() < 1e-9);
        assert_eq!(mystery.unpriced_requests, 3);
        assert_eq!(mystery.measured_usd + mystery.estimated_usd, 0.0);
        assert!((r.total.ai_credits - 1.75).abs() < 1e-9);
        assert_eq!(r.total.total_usd(), 0.0, "credits are not USD");
        let se = session(vec![credits("mystery", Some(2.0))]);
        let r = analyze(
            &[se],
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Session,
        );
        assert!((r.sessions[0].ai_credits - 2.0).abs() < 1e-9);
    }

    /// Not the bundled table: a refresh of it would change what these ids match.
    fn family_table() -> PriceTable {
        PriceTable::parse(
            r#"{"claude-opus-5":{"input":5,"output":25},
                "claude-opus-5-5":{"input":4,"output":20}}"#,
        )
        .unwrap()
    }

    #[test]
    fn computed_requests_of_another_version_are_named_in_the_report_rows_total_and_sessions() {
        let at = |model: &str, cost| usage(Some(model), 1_000_000, 0, cost);
        let mut a = session(vec![
            at("claude-opus-5-9", None),
            at("claude-opus-5-9", None),
            at("claude-opus-5-9", Some(1.0)), // reported: not counted
            at("claude-opus-5-5", None),
        ]);
        a.session.project_dir = Some("/a".into());
        let mut b = SessionEvents::new(Session::new("b", Source::ClaudeCode));
        b.session.project_dir = Some("/b".into());
        b.push(None, at("claude-opus-5-8", None));
        let mut c = SessionEvents::new(Session::new("c", Source::OpenCode));
        c.session.project_dir = Some("/c".into());
        c.push(None, at("claude-opus-5-7", Some(2.0)));
        let sessions = [a, b, c];
        let both = BTreeMap::from([
            ("claude-opus-5-8".to_owned(), "claude-opus-5".to_owned()),
            ("claude-opus-5-9".to_owned(), "claude-opus-5".to_owned()),
        ]);
        let one = |m: &str| BTreeMap::from([(m.to_owned(), "claude-opus-5".to_owned())]);
        for group in [
            Grouping::Model,
            Grouping::Project,
            Grouping::Branch,
            Grouping::Issue,
            Grouping::Session,
        ] {
            let r = analyze(&sessions, &Period::default(), &family_table(), group);
            let counts: Vec<(&str, &str, u64)> = r
                .priced_as_models
                .iter()
                .map(|(m, p)| (m.as_str(), p.priced_as.as_str(), p.requests))
                .collect();
            assert_eq!(
                counts,
                [
                    ("claude-opus-5-8", "claude-opus-5", 1),
                    ("claude-opus-5-9", "claude-opus-5", 2)
                ],
                "{group:?}"
            );
            assert_eq!(r.total.priced_as, both, "{group:?}");
        }
        let projects = analyze(
            &sessions,
            &Period::default(),
            &family_table(),
            Grouping::Project,
        );
        let row = |key: &str| {
            &projects
                .rows
                .iter()
                .find(|r| r.key == key)
                .unwrap()
                .priced_as
        };
        assert_eq!(*row("/a"), one("claude-opus-5-9"));
        assert_eq!(*row("/b"), one("claude-opus-5-8"));
        assert!(row("/c").is_empty(), "only a reported cost");
        let r = analyze(
            &sessions,
            &Period::default(),
            &family_table(),
            Grouping::Session,
        );
        let of = |id: &str| {
            &r.sessions
                .iter()
                .find(|s| s.session == id)
                .unwrap()
                .priced_as
        };
        assert_eq!(*of("s"), one("claude-opus-5-9"));
        assert_eq!(*of("b"), one("claude-opus-5-8"));
        assert!(of("c").is_empty());
    }

    #[test]
    fn the_fields_of_another_version_are_absent_when_there_is_none() {
        let se = session(vec![usage(Some("claude-opus-5-5"), 1_000, 0, None)]);
        let r = analyze(
            &[se],
            &Period::default(),
            &family_table(),
            Grouping::Session,
        );
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("priced_as"), "{json}");
    }

    #[test]
    fn session_grouping_has_a_row_per_session_with_peak_context_and_subagent_share() {
        let sub = |input, cost| {
            EventKind::Usage(Usage {
                model: Some("claude-sonnet-5-5".into()),
                input,
                cost_usd: Some(cost),
                subagent: true,
                ..Usage::default()
            })
        };
        let mut a = session(vec![
            usage(Some("claude-sonnet-5-5"), 500, 0, Some(0.75)),
            usage(Some("claude-sonnet-5-5"), 900, 0, Some(0.25)),
            sub(5_000, 1.0),
        ]);
        a.session.branch = Some("feat/12-x".into());
        let mut b = SessionEvents::new(Session::new("b", Source::OpenCode));
        b.push(None, usage(Some("mystery"), 10, 10, None));
        let idle = SessionEvents::new(Session::new("c", Source::CopilotCli));
        let r = analyze(
            &[b, idle, a],
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Session,
        );
        let ids: Vec<&str> = r.sessions.iter().map(|s| s.session.as_str()).collect();
        assert_eq!(ids, ["s", "b", "c"], "known cost first, then unknown");
        let s = &r.sessions[0];
        assert_eq!((s.requests, s.main_requests), (3, 2));
        assert_eq!(s.peak_context, 900, "subagent requests do not count");
        assert_eq!(s.issue.as_deref(), Some("#12"));
        assert!((s.total_usd() - 2.0).abs() < 1e-9);
        assert_eq!(s.subagent_share(), Some(0.5));
        for unknown in &r.sessions[1..] {
            assert!(!unknown.cost_known(), "{} is n/a, not 0", unknown.session);
            assert_eq!(unknown.subagent_share(), None);
        }
    }

    #[test]
    fn a_session_outcome_counts_its_delivered_results_and_is_unknown_for_unsupported_sources() {
        let delivered = |kind, measured| EventKind::Delivered { kind, measured };
        let make = |source, kinds: Vec<EventKind>| {
            let mut se = SessionEvents::new(Session::new("s", source));
            for k in kinds {
                se.push(None, k);
            }
            se
        };
        let measured = make(
            Source::CopilotCli,
            vec![
                delivered(DeliveredKind::Commit, true),
                delivered(DeliveredKind::Commit, true),
                delivered(DeliveredKind::PullRequest, true),
            ],
        );
        assert_eq!(
            session_outcome(&measured),
            Some(SessionOutcome {
                commits: 2,
                pull_requests: 1,
                measured: true
            })
        );
        let estimated = make(
            Source::ClaudeCode,
            vec![delivered(DeliveredKind::Commit, false)],
        );
        assert_eq!(
            session_outcome(&estimated),
            Some(SessionOutcome {
                commits: 1,
                pull_requests: 0,
                measured: false
            })
        );
        let none = make(Source::OpenCode, Vec::new());
        assert_eq!(
            session_outcome(&none),
            Some(SessionOutcome {
                commits: 0,
                pull_requests: 0,
                measured: false
            }),
            "a supported source without results delivered nothing: 0, estimated"
        );
        for source in [Source::VsCodeCopilot, Source::Otel] {
            assert_eq!(session_outcome(&make(source, Vec::new())), None);
        }
        let r = analyze(
            &[measured, make(Source::Otel, Vec::new())],
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Session,
        );
        let row = |source| r.sessions.iter().find(|s| s.source == source).unwrap();
        let copilot = row(Source::CopilotCli);
        assert_eq!(
            (
                copilot.commits,
                copilot.pull_requests,
                copilot.outcome_measured
            ),
            (Some(2), Some(1), true)
        );
        let otel = row(Source::Otel);
        assert_eq!((otel.commits, otel.pull_requests), (None, None));
        assert!(!otel.outcome_measured);
    }

    #[test]
    fn requests_without_a_model_use_the_session_model_or_are_unknown() {
        let mut se = session(vec![usage(None, 1_000_000, 0, None)]);
        se.session.model = Some("claude-sonnet-5-5".into());
        let unknown = session(vec![usage(None, 5, 5, None)]);
        let r = by_model(&[se, unknown], &PriceTable::bundled());
        assert!((r.rows[0].estimated_usd - 2.0).abs() < 1e-9);
        assert_eq!(r.unpriced_models.get("unknown"), Some(&1));
    }

    #[test]
    fn issue_numbers_are_read_from_branch_names() {
        for (branch, want) in [
            ("feat/123-title", Some(123)),
            ("123-title", Some(123)),
            ("issue-45", Some(45)),
            ("fix/gh-7890-crash", Some(7890)),
            ("bugfix/Issues_88", Some(88)),
            ("main", None),
            ("feat/oauth2-login", None),
            ("feat/v2", None),
            ("release/2026-10-10", None),
            ("feat/9-too-short", None),
            ("feat/1234567-too-long", None),
            ("topic-123", None),
            ("HEAD", None),
        ] {
            assert_eq!(issue_number(branch), want, "{branch}");
        }
    }

    #[test]
    fn the_issue_comes_from_the_branch_then_the_first_commit() {
        let commit = |issue| EventKind::CommitIssue { issue };
        let mut branch_only = session(vec![]);
        branch_only.session.branch = Some("feat/12-x".into());
        assert_eq!(session_issue(&branch_only), Some((12, IssueSource::Branch)));
        let mut commit_only = session(vec![commit(502), commit(503)]);
        commit_only.session.branch = Some("release/next".into());
        assert_eq!(
            session_issue(&commit_only),
            Some((502, IssueSource::Commit)),
            "the first commit wins"
        );
        let mut both = session(vec![commit(502)]);
        both.session.branch = Some("feat/12-x".into());
        assert_eq!(session_issue(&both), Some((12, IssueSource::Branch)));
        assert_eq!(session_issue(&session(vec![])), None);
    }

    #[test]
    fn an_issue_row_names_its_weakest_source() {
        let u = || usage(Some("claude-sonnet-5-5"), 1_000, 0, None);
        let sessions = [
            on("/a", Some("feat/12-x"), vec![u()]),
            on(
                "/a",
                Some("release/next"),
                vec![EventKind::CommitIssue { issue: 12 }, u()],
            ),
            on("/a", Some("feat/13-y"), vec![u()]),
            on("/a", None, vec![u()]),
        ];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Issue,
        );
        let source = |key: &str| r.rows.iter().find(|r| r.key == key).unwrap().issue_source;
        assert_eq!(source("#12"), Some(IssueSource::Commit));
        assert_eq!(source("#13"), Some(IssueSource::Branch));
        assert_eq!(source(UNASSIGNED), None);
        assert_eq!(r.total.issue_source, None);
        let by_branch = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Branch,
        );
        assert!(by_branch.rows.iter().all(|r| r.issue_source.is_none()));
    }

    fn on(project: &str, branch: Option<&str>, kinds: Vec<EventKind>) -> SessionEvents {
        let mut se = session(kinds);
        se.session.project_dir = Some(project.into());
        se.session.branch = branch.map(Into::into);
        se
    }

    #[test]
    fn groupings_partition_the_total() {
        let u = || usage(Some("claude-sonnet-5-5"), 1_000_000, 0, None); // $2.00
        let sessions = [
            on("/a", Some("feat/12-x"), vec![u(), u()]),
            on("/a", Some("feat/12-y"), vec![u()]),
            on("/b", Some("main"), vec![u()]),
            on("/b", None, vec![u()]),
        ];
        let prices = PriceTable::bundled();
        let total = analyze(&sessions, &Period::default(), &prices, Grouping::Model)
            .total
            .total_usd();
        assert!((total - 10.0).abs() < 1e-9);
        for g in [Grouping::Project, Grouping::Branch, Grouping::Issue] {
            let r = analyze(&sessions, &Period::default(), &prices, g);
            let sum: f64 = r.rows.iter().map(CostRow::total_usd).sum();
            assert!((sum - total).abs() < 1e-9, "{g:?}");
            assert!((r.total.total_usd() - total).abs() < 1e-9);
        }
        let issues = analyze(&sessions, &Period::default(), &prices, Grouping::Issue);
        assert_eq!(issues.rows[0].key, "#12");
        assert!((issues.rows[0].total_usd() - 6.0).abs() < 1e-9);
        assert_eq!(issues.rows[1].key, UNASSIGNED);
        let projects = analyze(&sessions, &Period::default(), &prices, Grouping::Project);
        assert_eq!(
            projects
                .rows
                .iter()
                .map(|r| r.key.as_str())
                .collect::<Vec<_>>(),
            ["/a", "/b"]
        );
        let branches = analyze(&sessions, &Period::default(), &prices, Grouping::Branch);
        assert!(branches.rows.iter().any(|r| r.key == NO_BRANCH));
    }

    #[test]
    fn what_if_applies_the_other_models_prices_to_the_same_tokens() {
        let se = session(vec![
            usage(Some("claude-sonnet-5-5"), 1_000_000, 0, None), // actual $2, haiku 4.5 $1
            usage(Some("claude-sonnet-5-5"), 0, 1_000_000, None), // actual $10, haiku 4.5 $5
            usage(Some("claude-opus-5-5"), 1_000_000, 0, Some(9.0)), // reported $9, haiku $1
            usage(Some("mystery"), 5, 5, None),                   // no actual price: excluded
        ]);
        let r = what_if(
            &[se],
            &Period::default(),
            &PriceTable::bundled(),
            "claude-haiku-4-5",
        );
        let sonnet = r
            .rows
            .iter()
            .find(|x| x.model == "claude-sonnet-5-5")
            .unwrap();
        assert_eq!(sonnet.requests, 2);
        assert!((sonnet.actual_usd - 12.0).abs() < 1e-9);
        assert!((sonnet.what_if_usd - 6.0).abs() < 1e-9);
        assert!((r.total.actual_usd - 21.0).abs() < 1e-9);
        assert!((r.total.what_if_usd - 7.0).abs() < 1e-9);
        assert_eq!((r.total.requests, r.total.excluded_requests), (3, 1));
        assert_eq!(
            r.rows[0].model, "claude-sonnet-5-5",
            "sorted by actual cost"
        );
    }

    #[test]
    fn what_if_keeps_the_one_hour_split_of_a_cache_write() {
        let write = EventKind::Usage(Usage {
            model: Some("claude-opus-4-8".into()),
            cache_write: 1_000_000,
            cache_write_1h: 800_000,
            ..Usage::default()
        });
        let r = what_if(
            &[session(vec![write])],
            &Period::default(),
            &PriceTable::bundled(),
            "claude-haiku-4-5",
        );
        // 200k at $6.25 and 800k at $10; with Haiku 4.5 at $1.25 and $2.
        assert!((r.total.actual_usd - 9.25).abs() < 1e-9);
        assert!((r.total.what_if_usd - 1.85).abs() < 1e-9);
    }

    #[test]
    fn a_target_without_a_price_excludes_everything() {
        let se = session(vec![usage(Some("claude-sonnet-5-5"), 1_000_000, 0, None)]);
        let r = what_if(
            &[se],
            &Period::default(),
            &PriceTable::bundled(),
            "unknown-model",
        );
        assert_eq!((r.total.requests, r.total.excluded_requests), (0, 1));
        assert_eq!(r.total.what_if_usd, 0.0);
    }

    /// A session of `project` that paid `usd` (client-reported unless `None`) and delivered
    /// `commits` commits and `prs` pull requests, `measured` as the client recorded them.
    fn delivering(
        id: &str,
        source: Source,
        project: &str,
        usd: Option<f64>,
        commits: u32,
        prs: u32,
        measured: bool,
    ) -> SessionEvents {
        let mut se = SessionEvents::new(Session::new(id, source));
        se.session.project_dir = Some(PathBuf::from(project));
        let model = if usd.is_some() {
            "claude-sonnet-5-5"
        } else {
            "mystery"
        };
        se.push(None, usage(Some(model), 10, 10, usd));
        for _ in 0..commits {
            se.push(
                None,
                EventKind::Delivered {
                    kind: DeliveredKind::Commit,
                    measured,
                },
            );
        }
        for _ in 0..prs {
            se.push(
                None,
                EventKind::Delivered {
                    kind: DeliveredKind::PullRequest,
                    measured,
                },
            );
        }
        se
    }

    fn row<'a>(r: &'a CostReport, key: &str) -> &'a CostRow {
        r.rows.iter().find(|x| x.key == key).unwrap()
    }

    #[test]
    fn a_project_row_sums_the_outcome_of_its_sessions_and_divides_the_cost() {
        let sessions = [
            delivering("a", Source::CopilotCli, "/p", Some(4.0), 2, 1, true),
            delivering("b", Source::CopilotCli, "/p", Some(2.0), 1, 0, true),
        ];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Project,
        );
        let p = row(&r, "/p");
        assert_eq!((p.commits, p.pull_requests), (Some(3), Some(1)));
        assert_eq!(p.outcome_measured, Some(true));
        assert_eq!(p.usd_per_commit, Some(2.0));
        assert_eq!(p.usd_per_pull_request, Some(6.0));
        assert!(!p.outcome_estimated(), "measured counts and measured cost");
        assert!(!p.outcome_partial);
        assert_eq!(r.total.commits, Some(3));
        assert_eq!(r.total.usd_per_commit, Some(2.0));
    }

    #[test]
    fn a_row_without_a_commit_or_a_price_has_no_cost_per_result() {
        let sessions = [
            delivering("a", Source::CopilotCli, "/none", Some(3.0), 0, 0, true),
            delivering(
                "b",
                Source::CopilotCli,
                "/commit-only",
                Some(3.0),
                1,
                0,
                true,
            ),
            delivering("c", Source::CopilotCli, "/unpriced", None, 2, 1, true),
        ];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Project,
        );
        let none = row(&r, "/none");
        assert_eq!(none.commits, Some(0), "0 commits are known, not n/a");
        assert_eq!(
            (none.usd_per_commit, none.usd_per_pull_request),
            (None, None)
        );
        let commit_only = row(&r, "/commit-only");
        assert_eq!(commit_only.usd_per_commit, Some(3.0));
        assert_eq!(commit_only.usd_per_pull_request, None);
        let unpriced = row(&r, "/unpriced");
        assert_eq!(unpriced.commits, Some(2));
        assert_eq!(
            (unpriced.usd_per_commit, unpriced.usd_per_pull_request),
            (None, None),
            "an unknown cost is not 0"
        );
    }

    #[test]
    fn counts_from_tool_calls_or_estimated_cost_make_the_cost_per_result_an_estimate() {
        let sessions = [
            delivering("a", Source::ClaudeCode, "/tools", Some(2.0), 1, 0, false),
            delivering("b", Source::CopilotCli, "/priced", None, 0, 0, true),
        ];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Project,
        );
        let tools = row(&r, "/tools");
        assert_eq!(tools.outcome_measured, Some(false));
        assert!(tools.outcome_estimated(), "a lower bound from tool calls");
        let mut estimated = delivering("c", Source::CopilotCli, "/est", None, 1, 0, true);
        estimated.push(
            None,
            usage(Some("claude-sonnet-5-5"), 1_000_000, 0, None), // estimated $3
        );
        let r = analyze(
            &[estimated],
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Project,
        );
        let est = row(&r, "/est");
        assert_eq!(est.outcome_measured, Some(true));
        assert!(est.estimated_usd > 0.0 && est.outcome_estimated());
    }

    #[test]
    fn the_grouping_by_model_has_no_outcome_fields() {
        let sessions = [delivering(
            "a",
            Source::CopilotCli,
            "/p",
            Some(4.0),
            2,
            1,
            true,
        )];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Model,
        );
        for x in r.rows.iter().chain([&r.total]) {
            assert_eq!((x.commits, x.pull_requests), (None, None));
            assert_eq!(x.outcome_measured, None);
            assert_eq!((x.usd_per_commit, x.usd_per_pull_request), (None, None));
        }
        let json = serde_json::to_value(&r.total).unwrap();
        assert!(json.get("commits").is_none() && json.get("usd_per_commit").is_none());
    }

    #[test]
    fn unsupported_sources_show_n_a_and_a_mixed_row_counts_the_supported_sessions() {
        let sessions = [
            delivering("a", Source::VsCodeCopilot, "/only", Some(1.0), 0, 0, false),
            delivering("b", Source::VsCodeCopilot, "/mixed", Some(1.0), 0, 0, false),
            delivering("c", Source::CopilotCli, "/mixed", Some(3.0), 2, 0, true),
        ];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Project,
        );
        let only = row(&r, "/only");
        assert_eq!((only.commits, only.usd_per_commit), (None, None));
        assert!(!only.outcome_partial);
        let mixed = row(&r, "/mixed");
        assert_eq!(mixed.commits, Some(2));
        assert!(mixed.outcome_partial);
        assert_eq!(mixed.usd_per_commit, Some(2.0), "the cost of both sessions");
    }

    #[test]
    fn a_session_row_gains_the_two_cost_columns() {
        let sessions = [delivering(
            "a",
            Source::CopilotCli,
            "/p",
            Some(6.0),
            3,
            1,
            true,
        )];
        let r = analyze(
            &sessions,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Session,
        );
        let s = &r.sessions[0];
        assert_eq!(s.usd_per_commit, Some(2.0));
        assert_eq!(s.usd_per_pull_request, Some(6.0));
        let unsupported = [delivering(
            "v",
            Source::VsCodeCopilot,
            "/p",
            Some(1.0),
            0,
            0,
            false,
        )];
        let r = analyze(
            &unsupported,
            &Period::default(),
            &PriceTable::bundled(),
            Grouping::Session,
        );
        assert_eq!(r.sessions[0].usd_per_commit, None);
    }

    fn time(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn period(since: Option<&str>, until: Option<&str>) -> Period {
        Period {
            since: since.map(time),
            until: until.map(time),
        }
    }

    const SPLIT: &str = "2026-10-02T00:00:00Z";

    /// A session of October 1st and 2nd with a commit on each day. Its requests: an estimated $2.00
    /// (large context) and a reported $1.00 on the first day, a reported $3.00 exactly at [`SPLIT`],
    /// and one without a price.
    fn two_days() -> SessionEvents {
        let mut s = Session::new("long", Source::CopilotCli);
        s.project_dir = Some("/p".into());
        s.branch = Some("feat/12-x".into());
        s.started_at = Some(time("2026-10-01T10:00:00Z"));
        s.ended_at = Some(time("2026-10-02T10:00:00Z"));
        let mut se = SessionEvents::new(s);
        let mut at = |t: &str, kind| se.push(Some(time(t)), kind);
        let commit = || EventKind::Delivered {
            kind: DeliveredKind::Commit,
            measured: true,
        };
        let sonnet = Some("claude-sonnet-5-5");
        at("2026-10-01T10:00:00Z", usage(sonnet, 1_000_000, 0, None));
        at("2026-10-01T11:00:00Z", commit());
        at("2026-10-01T23:59:59Z", usage(sonnet, 20, 2, Some(1.0)));
        at(SPLIT, usage(Some("claude-opus-5-5"), 30, 3, Some(3.0)));
        at("2026-10-02T09:00:00Z", commit());
        at("2026-10-02T10:00:00Z", usage(Some("mystery"), 40, 4, None));
        se
    }

    const GROUPINGS: [Grouping; 5] = [
        Grouping::Model,
        Grouping::Project,
        Grouping::Branch,
        Grouping::Issue,
        Grouping::Session,
    ];

    #[test]
    fn a_period_split_inside_a_session_adds_up_to_the_whole_in_every_grouping() {
        let sessions = [two_days()];
        let prices = PriceTable::bundled();
        let (first, second) = (period(None, Some(SPLIT)), period(Some(SPLIT), None));
        for group in GROUPINGS {
            let of = |p: &Period| analyze(&sessions, p, &prices, group).total;
            let (whole, a, b) = (of(&Period::default()), of(&first), of(&second));
            assert_eq!((a.requests, b.requests), (2, 2), "{group:?}");
            assert_eq!((a.input, b.input), (1_000_020, 70), "{group:?}");
            assert_eq!((whole.requests, whole.input), (4, 1_000_090), "{group:?}");
            assert_eq!(a.output + b.output, whole.output, "{group:?}");
            assert_eq!((a.unpriced_requests, b.unpriced_requests), (0, 1));
            assert!((a.total_usd() - 3.0).abs() < 1e-9, "{group:?}");
            assert!((b.total_usd() - 3.0).abs() < 1e-9, "{group:?}");
            assert!((whole.total_usd() - 6.0).abs() < 1e-9, "{group:?}");
        }
    }

    #[test]
    fn what_if_compares_the_requests_of_the_period_only() {
        let sessions = [two_days()];
        let prices = PriceTable::bundled();
        let of = |p: &Period| what_if(&sessions, p, &prices, "claude-haiku-4-5").total;
        let first = of(&period(None, Some(SPLIT)));
        assert_eq!((first.requests, first.excluded_requests), (2, 0));
        assert!((first.actual_usd - 3.0).abs() < 1e-9);
        let second = of(&period(Some(SPLIT), None));
        assert_eq!((second.requests, second.excluded_requests), (1, 1));
        assert!((second.actual_usd - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_session_row_has_the_requests_of_the_period_and_the_figures_of_the_whole_session() {
        let sessions = [two_days()];
        let row = |p: &Period| {
            let r = analyze(&sessions, p, &PriceTable::bundled(), Grouping::Session);
            r.sessions[0].clone()
        };
        let (first, second) = (
            row(&period(None, Some(SPLIT))),
            row(&period(Some(SPLIT), None)),
        );
        assert!(!first.ended_in_period, "it goes on after the period");
        assert!(second.ended_in_period);
        assert_eq!(first.models, ["claude-sonnet-5-5"]);
        assert_eq!(second.models, ["claude-opus-5-5", "mystery"]);
        assert_eq!((second.requests, second.input), (2, 70));
        for s in [&first, &second] {
            assert_eq!(s.duration_ms, Some(24 * 3_600_000));
            assert_eq!(s.peak_context, 1_000_000);
            assert_eq!(s.commits, Some(2));
            assert_eq!(s.usd_per_commit, Some(3.0), "$6.00 over two commits");
        }
        assert_eq!(second.estimated_usd, 0.0);
        assert!(
            second.outcome_estimated(),
            "the $2.00 estimated before the period are in the cost per commit"
        );
    }

    #[test]
    fn the_cost_per_commit_of_a_group_is_the_whole_cost_of_the_sessions_that_end_in_the_period() {
        let mut other = delivering("b", Source::CopilotCli, "/p", Some(4.0), 1, 0, true);
        other.session.ended_at = Some(time("2026-10-01T12:00:00Z"));
        let sessions = [two_days(), other];
        let of = |p: &Period| {
            let r = analyze(&sessions, p, &PriceTable::bundled(), Grouping::Project);
            (row(&r, "/p").clone(), r.total)
        };
        let (first, total) = of(&period(None, Some(SPLIT)));
        assert!((first.total_usd() - 7.0).abs() < 1e-9, "$3.00 and $4.00");
        for r in [&first, &total] {
            assert_eq!(r.commits, Some(1), "only the session that ended");
            assert_eq!(r.usd_per_commit, Some(4.0));
            assert!(!r.outcome_estimated());
        }
        let (second, total) = of(&period(Some(SPLIT), None));
        assert!((second.total_usd() - 3.0).abs() < 1e-9);
        for r in [&second, &total] {
            assert_eq!(r.commits, Some(2));
            assert_eq!(r.usd_per_commit, Some(3.0), "the whole $6.00");
            assert!(r.outcome_estimated(), "a part of it is estimated");
        }
    }

    #[test]
    fn a_group_without_a_session_that_ends_in_the_period_has_no_results() {
        let r = analyze(
            &[two_days()],
            &period(None, Some(SPLIT)),
            &PriceTable::bundled(),
            Grouping::Issue,
        );
        let issue = row(&r, "#12");
        assert_eq!(issue.requests, 2);
        assert_eq!((issue.commits, issue.usd_per_commit), (None, None));
        assert_eq!(r.total.commits, None);
    }

    #[test]
    fn a_session_that_only_ends_in_the_period_brings_its_results_and_no_cost() {
        // The recorded end is later than the last request.
        let after = period(Some("2026-10-02T10:00:00.5Z"), None);
        let mut se = two_days();
        se.session.ended_at = Some(time("2026-10-02T10:00:01Z"));
        let r = analyze(&[se], &after, &PriceTable::bundled(), Grouping::Project);
        let p = row(&r, "/p");
        assert_eq!((p.requests, p.total_usd()), (0, 0.0));
        assert_eq!((p.commits, p.usd_per_commit), (Some(2), Some(3.0)));
    }

    /// A session with one request of $1.00 per time in `at`, ending at `ended`.
    fn requests_at(id: &str, at: &[Option<&str>], ended: Option<&str>) -> SessionEvents {
        let mut se = SessionEvents::new(Session::new(id, Source::ClaudeCode));
        se.session.ended_at = ended.map(time);
        for t in at {
            se.push(
                t.map(time),
                usage(Some("claude-sonnet-5-5"), 10, 5, Some(1.0)),
            );
        }
        se
    }

    fn days(sessions: &[SessionEvents], p: &Period, zone: &str, now: &str) -> CostReport {
        analyze_in(
            sessions,
            p,
            &PriceTable::bundled(),
            Grouping::Day,
            &TimeZone::get(zone).unwrap(),
            time(now),
        )
    }

    fn requests_by_key(r: &CostReport) -> Vec<(&str, u64)> {
        r.rows
            .iter()
            .map(|x| (x.key.as_str(), x.requests))
            .collect()
    }

    const NOW: &str = "2026-10-05T12:00:00Z";

    #[test]
    fn a_request_counts_on_its_own_day_and_the_days_between_are_zeros_oldest_first() {
        // The session ends two days after its first request.
        let se = requests_at(
            "s",
            &[Some("2026-10-01T10:00:00Z"), Some("2026-10-03T10:00:00Z")],
            Some("2026-10-03T10:00:00Z"),
        );
        let r = days(&[se], &Period::default(), "UTC", NOW);
        assert_eq!(
            requests_by_key(&r),
            [
                ("2026-10-01", 1),
                ("2026-10-02", 0),
                ("2026-10-03", 1),
                ("2026-10-04", 0),
                ("2026-10-05", 0),
            ],
            "from the first request to now"
        );
        assert_eq!(r.rows[1], CostRow::new("2026-10-02"));
        assert_eq!(r.undated, Some(Undated::default()));
        assert_eq!((r.total.requests, r.total.commits), (2, None));
    }

    #[test]
    fn the_days_go_from_since_to_the_last_instant_before_until() {
        let se = requests_at("s", &[Some("2026-10-03T10:00:00Z")], None);
        let p = period(Some("2026-10-02T00:00:00Z"), Some("2026-10-05T00:00:00Z"));
        let r = days(&[se], &p, "UTC", NOW);
        assert_eq!(
            requests_by_key(&r),
            [("2026-10-02", 0), ("2026-10-03", 1), ("2026-10-04", 0)]
        );
    }

    #[test]
    fn a_period_without_a_request_has_no_rows() {
        let se = requests_at("s", &[Some("2026-10-01T10:00:00Z")], None);
        let p = period(Some("2026-10-02T00:00:00Z"), None);
        let r = days(&[se], &p, "UTC", NOW);
        assert_eq!(r.rows, []);
        assert_eq!(days(&[], &p, "UTC", NOW).rows, []);
    }

    #[test]
    fn the_day_is_the_day_of_the_zone() {
        let se = requests_at("s", &[Some("2026-09-30T22:30:00Z")], None);
        let r = days(
            &[se],
            &Period::default(),
            "Europe/Zurich",
            "2026-10-01T12:00:00Z",
        );
        assert_eq!(requests_by_key(&r), [("2026-10-01", 1)]);
    }

    #[test]
    fn requests_without_a_time_are_counted_and_said() {
        let sessions = [
            requests_at(
                "dated",
                &[None, Some("2026-10-01T10:00:00Z")],
                Some("2026-10-02T10:00:00Z"),
            ),
            requests_at("timeless", &[None, None], None),
        ];
        let p = period(None, Some("2026-10-03T00:00:00Z"));
        let r = days(&sessions, &p, "UTC", NOW);
        assert_eq!(
            requests_by_key(&r),
            [("2026-10-01", 1), ("2026-10-02", 1), (NO_DATE, 2)],
            "without a date comes last"
        );
        assert_eq!(
            r.undated,
            Some(Undated {
                requests_dated_by_session: 1,
                sessions_without_time: 1,
                requests_without_date: 2,
            })
        );
    }

    #[test]
    fn the_days_add_up_to_the_total_of_the_other_groupings() {
        let mut unpriced = requests_at("u", &[None], Some("2026-10-02T08:00:00Z"));
        unpriced.push(
            Some(time("2026-10-01T08:00:00Z")),
            usage(Some("mystery"), 7, 3, None),
        );
        let sessions = [two_days(), unpriced, requests_at("t", &[None], None)];
        for p in [Period::default(), period(None, Some(SPLIT))] {
            let day = days(&sessions, &p, "UTC", NOW);
            let mut sum = CostRow::new("total");
            for row in &day.rows {
                sum.add(row);
            }
            for group in [
                Grouping::Model,
                Grouping::Project,
                Grouping::Branch,
                Grouping::Issue,
                Grouping::Session,
            ] {
                let t = analyze(&sessions, &p, &PriceTable::bundled(), group).total;
                assert_eq!(
                    (sum.requests, sum.input, sum.output),
                    (t.requests, t.input, t.output),
                    "{group:?}"
                );
                assert_eq!(
                    (sum.cache_read, sum.cache_write, sum.unpriced_requests),
                    (t.cache_read, t.cache_write, t.unpriced_requests)
                );
                assert!((sum.measured_usd - t.measured_usd).abs() < 1e-9);
                assert!((sum.estimated_usd - t.estimated_usd).abs() < 1e-9);
            }
        }
    }
}
