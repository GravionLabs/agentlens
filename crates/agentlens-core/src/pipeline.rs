//! Ready-made runs over a registry: what the CLI and the reports call.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use jiff::{Timestamp, tz::TimeZone};

use crate::adapter::{Detection, Period, Registry, SessionFilter, SessionIter};
use crate::adapters::poimen;
use crate::analyzers::advice::{self, AdviceReport};
use crate::analyzers::budget::{self, BudgetReport};
use crate::analyzers::compare::{self, CompareReport};
use crate::analyzers::context::{self, ContextReport};
use crate::analyzers::cost::{self, CostReport, Grouping, WhatIfReport};
use crate::analyzers::cost_without::{self, ItemSpec, WithoutReport};
use crate::analyzers::efficiency::{self, CacheBy, EfficiencyReport};
use crate::analyzers::flow::{self, ErrorReport, GrowthReport, HooksReport};
use crate::analyzers::live::{self, LiveReport, LiveSession};
use crate::analyzers::resources::{self, ResourceReport};
use crate::analyzers::skills::{self, SkillReport};
use crate::analyzers::timeline::{self, SessionSummary, Timeline};
use crate::analyzers::unused::{self, UnusedReport};
use crate::budgets::Budget;
use crate::catalog;
use crate::env::Env;
use crate::instructions;
use crate::inventory::{self, Inventory};
use crate::model::{SessionEvents, Source};
use crate::references;
use crate::tokens::{CharsPerToken, TokenEstimator};
use crate::worktree::WorktreeResolver;

/// What one source holds on this machine.
#[derive(Debug, Clone)]
pub struct SourceScan {
    pub source: Source,
    pub detection: Detection,
    pub sessions: u64,
    pub events: u64,
    pub warnings: u64,
    /// Sessions that could not be read at all.
    pub errors: Vec<String>,
}

/// What one session adds to the sessions and the events of its source: only what the period counts.
pub(crate) fn source_counts(period: &Period, se: &SessionEvents) -> (u64, u64) {
    let events = se
        .events
        .iter()
        .filter(|e| period.counts(&se.session, e))
        .count();
    (u64::from(period.has_counted(se)), events as u64)
}

/// Counts what every selected adapter finds (all adapters if `only` is empty).
pub fn scan_sources(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
) -> Vec<SourceScan> {
    registry
        .adapters()
        .filter(|a| only.is_empty() || only.contains(&a.id()))
        .map(|a| {
            let mut scan = SourceScan {
                source: a.id(),
                detection: a.detect(env),
                sessions: 0,
                events: 0,
                warnings: 0,
                errors: Vec::new(),
            };
            if scan.detection.found {
                let mut resolver = WorktreeResolver::new();
                let period = filter.period();
                for r in a.sessions(env, filter) {
                    match r {
                        Ok(mut se) => {
                            resolver.apply(&mut se.session);
                            if !filter.matches(&se) {
                                continue;
                            }
                            let (sessions, events) = source_counts(&period, &se);
                            scan.sessions += sessions;
                            scan.events += events;
                            scan.warnings += se.warnings.len() as u64;
                        }
                        Err(e) => scan.errors.push(e.to_string()),
                    }
                }
            }
            scan
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct SkillRun {
    pub report: SkillReport,
    pub inventory: Inventory,
    /// The projects the sessions ran in.
    pub projects: Vec<PathBuf>,
    pub warnings: u64,
    pub errors: Vec<String>,
}

pub struct AdviceRun {
    pub report: AdviceReport,
    /// The installed skills, for the steps of the tips.
    pub skills: Vec<crate::inventory::SkillEntry>,
    /// The cost of all priced requests of the period; `None` without a price.
    pub period_cost_usd: Option<f64>,
    /// The class-weighted tokens of the period (the fallback of the tips' share).
    pub weighted_tokens: u64,
    /// The requests of the period (the divisor of a saving per 1,000 requests).
    pub requests: u64,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// The findings about the skills and requests of the period: what to change to save tokens, ranked by
/// what each would have saved, priced with `prices`.
pub fn advice_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    estimator: &dyn TokenEstimator,
    prices: &crate::prices::PriceTable,
) -> AdviceRun {
    let (sessions, errors) = read_sessions(registry, env, filter, only);
    let period = filter.period();
    advice_run_from(env, &sessions, &period, errors, estimator, prices)
}

/// Like [`advice_run`] on sessions that are read already (the windows of a check read once), for what
/// they did in `period`.
pub fn advice_run_from(
    env: &Env,
    sessions: &[SessionEvents],
    period: &Period,
    errors: Vec<String>,
    estimator: &dyn TokenEstimator,
    prices: &crate::prices::PriceTable,
) -> AdviceRun {
    let sessions: &[SessionEvents] = &period.up_to_end(sessions);
    // Advice holds no figure per day, so the zone does not matter.
    let run = skill_run_from(env, sessions, period, errors, estimator, &TimeZone::UTC);
    let catalog = catalog::scan(env, &run.projects, estimator);
    let references = references::scan(
        env,
        &run.projects,
        &idle_skills(&run.report),
        &run.inventory,
        &catalog,
    );
    let instructions = instructions::scan(env, &run.projects, estimator);
    let context_report = context::analyze(sessions, period, &instructions.files, estimator);
    let mcp = advice::mcp_servers(&context_report, sessions, period);
    let context_saving = advice::context_saving(sessions, period, prices);
    let retries = advice::retry_saving(sessions, period, prices);
    let model_mix = advice::model_mix_saving(sessions, period, prices);
    let hygiene = advice::hygiene_saving(sessions, period, prices);
    let delegation = advice::delegation_use(sessions, period);
    let no_outcome = advice::no_outcome_use(sessions, period);
    let cache_expiry = advice::cache_expiry_use(sessions, period, prices);
    let stuck = advice::stuck_use(sessions, period);
    let pricing = advice::Pricing::from_sessions(sessions, period, prices);
    let (period_cost_usd, weighted_tokens) = advice::period_totals(sessions, period, prices);
    AdviceRun {
        skills: run.inventory.skills.clone(),
        period_cost_usd,
        weighted_tokens,
        requests: run.report.totals.requests,
        report: advice::analyze_with(
            &run.report,
            &references,
            &mcp,
            &context_saving,
            &retries,
            &model_mix,
            &hygiene,
            &delegation,
            &no_outcome,
            &cache_expiry,
            &stuck,
            &pricing,
        ),
        warnings: run.warnings + catalog.warnings.len() as u64 + instructions.warnings.len() as u64,
        errors: run.errors,
    }
}

/// The installed skills that were unused in the period ([`skills::SkillStats::is_unused`]).
fn idle_skills(report: &SkillReport) -> Vec<&str> {
    report
        .skills
        .iter()
        .filter(|s| s.in_inventory && s.is_unused())
        .map(|s| s.name.as_str())
        .collect()
}

/// Reads the sessions with an event in the period, inventories the skills (user level plus the projects
/// the sessions ran in) and analyzes what they did in the period.
pub fn skill_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    estimator: &dyn TokenEstimator,
    tz: &TimeZone,
) -> SkillRun {
    let (sessions, errors) = read_sessions(registry, env, filter, only);
    let period = filter.period();
    let sessions = period.up_to_end(&sessions);
    skill_run_from(env, &sessions, &period, errors, estimator, tz)
}

/// Reads the sessions of the selected sources that pass the filter ([`SessionFilter::matches`]) once
/// and whole, with the errors of those that could not be read.
pub fn read_sessions(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
) -> (Vec<SessionEvents>, Vec<String>) {
    collect(registry.sessions(env, filter, only))
}

fn collect(read: SessionIter) -> (Vec<SessionEvents>, Vec<String>) {
    let mut sessions: Vec<SessionEvents> = Vec::new();
    let mut errors = Vec::new();
    for r in read {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    (sessions, errors)
}

/// `sessions` hold no event at or after the end of `period` ([`Period::up_to_end`]).
fn skill_run_from(
    env: &Env,
    sessions: &[SessionEvents],
    period: &Period,
    errors: Vec<String>,
    estimator: &dyn TokenEstimator,
    tz: &TimeZone,
) -> SkillRun {
    let warnings = sessions.iter().map(|s| s.warnings.len() as u64).sum();
    let projects: BTreeSet<PathBuf> = sessions
        .iter()
        .filter_map(|s| s.session.project_dir.clone())
        .collect();
    let projects: Vec<PathBuf> = projects.into_iter().collect();
    let inventory = inventory::scan(&inventory::locations(env, &projects), estimator);
    let report = skills::analyze_in(&inventory, sessions, period, estimator, tz);
    SkillRun {
        report,
        inventory,
        projects,
        warnings,
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct ContextRun {
    pub report: ContextReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions with an event in the period and analyzes the static context of its requests.
pub fn context_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    estimator: &dyn TokenEstimator,
) -> ContextRun {
    let (sessions, errors) = read_sessions(registry, env, filter, only);
    let period = filter.period();
    let sessions = period.up_to_end(&sessions);
    let projects: BTreeSet<PathBuf> = sessions
        .iter()
        .filter_map(|s| s.session.project_dir.clone())
        .collect();
    let projects: Vec<PathBuf> = projects.into_iter().collect();
    let instructions = instructions::scan(env, &projects, estimator);
    ContextRun {
        warnings: sessions
            .iter()
            .map(|s| s.warnings.len() as u64)
            .sum::<u64>()
            + instructions.warnings.len() as u64,
        report: context::analyze(&sessions, &period, &instructions.files, estimator),
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct UnusedRun {
    pub report: UnusedReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Which skills, agents and MCP servers were used in the period.
pub fn unused_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    estimator: &dyn TokenEstimator,
) -> UnusedRun {
    let (sessions, errors) = read_sessions(registry, env, filter, only);
    let period = filter.period();
    let sessions = period.up_to_end(&sessions);
    let projects: BTreeSet<PathBuf> = sessions
        .iter()
        .filter_map(|s| s.session.project_dir.clone())
        .collect();
    let projects: Vec<PathBuf> = projects.into_iter().collect();
    let inventory = inventory::scan(&inventory::locations(env, &projects), estimator);
    let instructions = instructions::scan(env, &projects, estimator);
    let catalog = catalog::scan(env, &projects, estimator);
    let skill_report =
        skills::analyze_in(&inventory, &sessions, &period, estimator, &TimeZone::UTC);
    let context_report = context::analyze(&sessions, &period, &instructions.files, estimator);
    let warnings = sessions
        .iter()
        .map(|s| s.warnings.len() as u64)
        .sum::<u64>()
        + inventory.warnings.len() as u64
        + catalog.warnings.len() as u64;
    let references = references::scan(
        env,
        &projects,
        &idle_skills(&skill_report),
        &inventory,
        &catalog,
    );
    UnusedRun {
        report: unused::analyze(
            &skill_report,
            &catalog,
            &context_report,
            &sessions,
            &period,
            &references,
        ),
        warnings,
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct FlowRun {
    pub growth: GrowthReport,
    pub tool_errors: ErrorReport,
    pub hooks: HooksReport,
    pub calls: crate::analyzers::calls::CallGraph,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// The `--role` filter: keeps the sessions that started at least one run of one of `roles`, with all
/// their requests (the analysis counts those of the period). No roles keeps everything; a session without runs never matches.
pub fn retain_roles(sessions: &mut Vec<SessionEvents>, roles: &[String]) {
    let roles: Vec<&str> = roles
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect();
    if roles.is_empty() {
        return;
    }
    sessions.retain(|se| {
        let have = efficiency::session_roles(se);
        roles.iter().any(|r| have.contains(*r))
    });
}

/// Reads the sessions with an event in the period and analyzes how they unfold in it.
pub fn flow_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    prices: &crate::prices::PriceTable,
) -> FlowRun {
    let mut sessions: Vec<SessionEvents> = Vec::new();
    let mut errors = Vec::new();
    for r in registry.sessions(env, filter, only) {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    retain_roles(&mut sessions, roles);
    let period = filter.period();
    FlowRun {
        growth: flow::growth_in(&sessions, &period, prices),
        tool_errors: flow::errors_in(&sessions, &period),
        hooks: flow::hooks_in(&sessions, &period),
        calls: crate::analyzers::calls::call_graph_in(&sessions, &period, prices),
        warnings: sessions.iter().map(|s| s.warnings.len() as u64).sum(),
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct CostRun {
    pub report: CostReport,
    /// Set if a what-if model was requested.
    pub what_if: Option<WhatIfReport>,
    /// Set if items to remove were named.
    pub without: Option<WithoutReport>,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions with an event in the period and prices the requests made in it.
#[allow(clippy::too_many_arguments)]
pub fn cost_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    prices: &crate::prices::PriceTable,
    group: Grouping,
    what_if: Option<&str>,
    without: &[ItemSpec],
    tz: &TimeZone,
) -> CostRun {
    let mut sessions: Vec<SessionEvents> = Vec::new();
    let mut errors = Vec::new();
    for r in registry.sessions(env, filter, only) {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    retain_roles(&mut sessions, roles);
    let period = filter.period();
    let mut warnings: u64 = sessions.iter().map(|s| s.warnings.len() as u64).sum();
    let without = (!without.is_empty()).then(|| {
        let estimator = CharsPerToken;
        let projects: BTreeSet<PathBuf> = sessions
            .iter()
            .filter_map(|s| s.session.project_dir.clone())
            .collect();
        let projects: Vec<PathBuf> = projects.into_iter().collect();
        let inventory = inventory::scan(&inventory::locations(env, &projects), &estimator);
        let catalog = catalog::scan(env, &projects, &estimator);
        warnings += inventory.warnings.len() as u64 + catalog.warnings.len() as u64;
        let report = cost_without::analyze(
            &period.up_to_end(&sessions),
            &period,
            prices,
            without,
            &inventory,
            &catalog,
            &estimator,
        );
        warnings += report.warnings.len() as u64;
        report
    });
    CostRun {
        warnings,
        report: cost::analyze_in(&sessions, &period, prices, group, tz, Timestamp::now()),
        what_if: what_if.map(|m| cost::what_if(&sessions, &period, prices, m)),
        without,
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct BudgetRun {
    pub report: BudgetReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions once, from the earliest start of the windows `budgets` have at `now`, and says
/// what each window has used. Without a budget nothing is read.
pub fn budget_run(
    registry: &Registry,
    env: &Env,
    budgets: &[Budget],
    prices: &crate::prices::PriceTable,
    tz: &TimeZone,
    now: Timestamp,
) -> Result<BudgetRun, String> {
    let windows = budgets
        .iter()
        .map(|b| budget::Window::at(b.per, now, tz))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(since) = windows.iter().map(|w| w.since).min() else {
        return Ok(BudgetRun {
            report: BudgetReport::default(),
            warnings: 0,
            errors: Vec::new(),
        });
    };
    let filter = SessionFilter {
        since: Some(since),
        ..SessionFilter::default()
    };
    let (sessions, errors) = read_sessions(registry, env, &filter, &[]);
    let uses = budgets
        .iter()
        .zip(&windows)
        .map(|(b, w)| budget::analyze(b, w, &sessions, prices, tz, now))
        .collect();
    Ok(BudgetRun {
        report: BudgetReport { budgets: uses },
        warnings: sessions.iter().map(|s| s.warnings.len() as u64).sum(),
        errors,
    })
}

#[derive(Debug, Clone)]
pub struct ResourceRun {
    pub report: ResourceReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions and the resource samples and aggregates the samples taken in the period. A
/// session is in the report if it has an event or a sample in the period.
///
/// Every session of every source is read and the selection applied afterwards: a sample can only be
/// tied to a session among all of them (see [`poimen::read_samples`]). The warnings are those of the
/// selected sessions and of the sample files; the latter are not narrowed by the selection.
#[allow(clippy::too_many_arguments)]
pub fn resource_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    group: Grouping,
    top: usize,
) -> ResourceRun {
    let (mut sessions, errors) = read_sessions(registry, env, &SessionFilter::default(), &[]);
    let all: Vec<_> = sessions.iter().map(|s| s.session.clone()).collect();
    let samples = poimen::read_samples(env, &all);
    let period = filter.period();
    let samples_in_period: Vec<_> = samples
        .samples
        .into_iter()
        .filter(|s| period.contains(s.at))
        .collect();
    let sampled: BTreeSet<(Source, &str)> = samples_in_period
        .iter()
        .map(|s| (s.source, s.session_id.as_str()))
        .collect();
    sessions.retain(|se| {
        (only.is_empty() || only.contains(&se.session.source))
            && filter.matches_id_and_project(&se.session)
            && (period.has_counted(se)
                || sampled.contains(&(se.session.source, se.session.id.as_str())))
    });
    retain_roles(&mut sessions, roles);
    ResourceRun {
        warnings: sessions
            .iter()
            .map(|s| s.warnings.len() as u64)
            .sum::<u64>()
            + samples.warnings.len() as u64,
        report: resources::analyze(&sessions, &samples_in_period, group, top),
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct EfficiencyRun {
    pub report: EfficiencyReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions and analyzes cache reuse and subagent share.
pub fn efficiency_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    prices: &crate::prices::PriceTable,
    by: CacheBy,
) -> EfficiencyRun {
    let mut sessions: Vec<SessionEvents> = Vec::new();
    let mut errors = Vec::new();
    for r in registry.sessions(env, filter, only) {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    retain_roles(&mut sessions, roles);
    EfficiencyRun {
        warnings: sessions.iter().map(|s| s.warnings.len() as u64).sum(),
        report: efficiency::analyze_in(&sessions, &filter.period(), prices, by),
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct CompareRun {
    pub report: CompareReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions and compares the sources.
pub fn compare_run(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    roles: &[String],
    estimator: &dyn TokenEstimator,
) -> CompareRun {
    let mut sessions: Vec<SessionEvents> = Vec::new();
    let mut errors = Vec::new();
    for r in registry.sessions(env, filter, only) {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    retain_roles(&mut sessions, roles);
    let projects: BTreeSet<PathBuf> = sessions
        .iter()
        .filter_map(|s| s.session.project_dir.clone())
        .collect();
    let projects: Vec<PathBuf> = projects.into_iter().collect();
    let inventory = inventory::scan(&inventory::locations(env, &projects), estimator);
    // The skill analysis per source: baseline, load and carry depend on the client. It reads each
    // session up to the end of the period, and the overhead of the period's requests and loads counts.
    let period = filter.period();
    let mut skill_overhead = std::collections::BTreeMap::new();
    for source in sessions
        .iter()
        .map(|s| s.session.source)
        .collect::<BTreeSet<_>>()
    {
        let of_source: Vec<SessionEvents> = sessions
            .iter()
            .filter(|s| s.session.source == source)
            .cloned()
            .collect();
        let of_source = period.up_to_end(&of_source);
        let report = skills::analyze_in(&inventory, &of_source, &period, estimator, &TimeZone::UTC);
        let overhead: u64 = report.skills.iter().map(|s| s.overhead_tokens()).sum();
        skill_overhead.insert(source, overhead);
    }
    CompareRun {
        warnings: sessions.iter().map(|s| s.warnings.len() as u64).sum(),
        report: compare::analyze_in(&sessions, &period, &skill_overhead),
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct LiveRun {
    pub report: LiveReport,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions with activity since `since` past the cache of the registry and says how they are
/// at `now`. `filter` selects by project and session id; its period is replaced.
pub fn live_run(
    registry: &Registry,
    env: &Env,
    filter: SessionFilter,
    only: &[Source],
    prices: &crate::prices::PriceTable,
    since: Timestamp,
    now: Timestamp,
) -> LiveRun {
    let filter = SessionFilter {
        since: Some(since),
        until: None,
        ..filter
    };
    let (sessions, errors) = collect(registry.sessions_uncached(env, &filter, only));
    LiveRun {
        warnings: sessions.iter().map(|s| s.warnings.len() as u64).sum(),
        report: live::analyze(&sessions, prices, since, now),
        errors,
    }
}

/// How far `status` looks back without a start, in minutes: the first window with a session ends the
/// search, which gives the same session as the longest one and usually reads only what runs.
const STATUS_WINDOWS: [u32; 3] = [15, 120, 1_440];

/// Which session `status` is about.
#[derive(Debug)]
pub enum StatusOf<'a> {
    /// The session with this id, whatever its directory or age.
    Session(&'a str),
    /// The most recently active session of `directory`, with activity since `since` (default: the
    /// last 24 hours).
    Directory {
        directory: &'a Path,
        since: Option<Timestamp>,
    },
}

#[derive(Debug, Clone)]
pub struct StatusRun {
    pub session: Option<LiveSession>,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// Reads the sessions past the cache of the registry and says how the one `of` names is at `now`. An
/// id that several sources have is an error.
pub fn status_run(
    registry: &Registry,
    env: &Env,
    of: StatusOf<'_>,
    only: &[Source],
    prices: &crate::prices::PriceTable,
    now: Timestamp,
) -> Result<StatusRun, String> {
    let read = |filter: SessionFilter| {
        let (mut sessions, errors) = collect(registry.sessions_uncached(env, &filter, only));
        // An export holds the sessions of several sources.
        sessions.retain(|se| only.is_empty() || only.contains(&se.session.source));
        let warnings = sessions.iter().map(|s| s.warnings.len() as u64).sum();
        (sessions, warnings, errors)
    };
    match of {
        StatusOf::Session(id) => {
            let (sessions, warnings, errors) = read(SessionFilter {
                session: vec![id.to_owned()],
                ..SessionFilter::default()
            });
            let sources: BTreeSet<Source> = sessions.iter().map(|s| s.session.source).collect();
            if sources.len() > 1 {
                let ids: Vec<&str> = sources.iter().map(|s| s.id()).collect();
                return Err(format!(
                    "session `{id}` is in several sources ({}): choose one of them as the source",
                    ids.join(", ")
                ));
            }
            Ok(StatusRun {
                session: live::current(&sessions, prices, Timestamp::MIN, now, |_| true),
                warnings,
                errors,
            })
        }
        StatusOf::Directory { directory, since } => {
            let directories = directories_of(directory);
            let starts = match since {
                Some(since) => vec![since],
                None => STATUS_WINDOWS
                    .iter()
                    .map(|minutes| live::window_start(*minutes, now))
                    .collect::<Result<_, _>>()?,
            };
            let mut run = StatusRun {
                session: None,
                warnings: 0,
                errors: Vec::new(),
            };
            for since in starts {
                let (sessions, warnings, errors) = read(SessionFilter {
                    since: Some(since),
                    ..SessionFilter::default()
                });
                let session = live::current(&sessions, prices, since, now, |s| {
                    live::ran_in(s, &directories, canonical)
                });
                run = StatusRun {
                    session,
                    warnings,
                    errors,
                };
                if run.session.is_some() {
                    break;
                }
            }
            Ok(run)
        }
    }
}

/// The path with links resolved; a directory that is gone stays as it is written.
fn canonical(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

/// The directories whose sessions belong to `directory`: itself and those above it up to the root of
/// its git working tree, or only itself outside one. A linked worktree is a working tree of its own.
fn directories_of(directory: &Path) -> Vec<PathBuf> {
    let directory = canonical(&std::path::absolute(directory).unwrap_or_else(|_| directory.into()));
    let above = directory
        .ancestors()
        .position(|dir| dir.join(".git").exists())
        .unwrap_or(0);
    directory
        .ancestors()
        .take(above + 1)
        .map(Path::to_path_buf)
        .collect()
}

/// The sessions of the selection, most recent first, for a session picker.
pub fn session_list(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
) -> (Vec<SessionSummary>, Vec<String>) {
    let mut sessions = Vec::new();
    let mut errors = Vec::new();
    for r in registry.sessions(env, filter, only) {
        match r {
            Ok(se) => sessions.push(se),
            Err(e) => errors.push(e.to_string()),
        }
    }
    (timeline::list_in(&sessions, &filter.period()), errors)
}

/// The complete timeline of one session, or `None` if it is not found among those of the period.
pub fn session_timeline(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    source: Source,
    id: &str,
    prices: &crate::prices::PriceTable,
) -> Option<Timeline> {
    registry
        .sessions(env, filter, &[source])
        .filter_map(Result::ok)
        .find(|s| s.session.id == id && s.session.source == source)
        .map(|s| timeline::timeline(&s, prices))
}

/// The call tree of the session `id`, searched in the sources of `only` (empty: all). An id that
/// several sources have is an error: the caller names the source.
pub fn session_call_tree(
    registry: &Registry,
    env: &Env,
    filter: &SessionFilter,
    only: &[Source],
    id: &str,
    prices: &crate::prices::PriceTable,
) -> Result<crate::analyzers::calls::CallTree, String> {
    let mut found: Vec<_> = registry
        .sessions(env, filter, only)
        .filter_map(Result::ok)
        .filter(|s| s.session.id == id)
        .collect();
    match found.len() {
        0 => Err(format!("session `{id}` not found")),
        1 => Ok(crate::analyzers::calls::call_tree(&found.remove(0), prices)),
        _ => {
            let sources: Vec<_> = found.iter().map(|s| s.session.source.id()).collect();
            Err(format!(
                "session `{id}` exists in several sources ({}); choose one with --source",
                sources.join(", ")
            ))
        }
    }
}
