//! The analyses as plain functions with one filter and one answer shape, shared by the desktop
//! application's commands and the MCP server (and usable by any other tool that embeds the core).
//!
//! Each function takes the same filter as the CLI (period, sources, project)
//! and returns the report types of the core, so the application shows the
//! numbers the CLI prints. The functions do not depend on Tauri and are tested
//! against fixture homes.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::adapter::{Registry, SessionFilter};
use crate::adapters::default_registry;
use crate::analyzers::advice::AdviceReport;
use crate::analyzers::budget::BudgetReport;
use crate::analyzers::calls::CallTree;
use crate::analyzers::compare::CompareReport;
use crate::analyzers::context::ContextReport;
use crate::analyzers::cost::{CostReport, Grouping, WhatIfReport};
use crate::analyzers::cost_without::{self, WithoutReport};
use crate::analyzers::efficiency::{CacheBy, EfficiencyReport};
use crate::analyzers::flow::{ErrorReport, GrowthReport, HooksReport};
use crate::analyzers::live::{self, LiveReport, LiveSession};
use crate::analyzers::resources::{self, ResourceReport};
use crate::analyzers::skills::SkillReport;
use crate::analyzers::timeline::{SessionSummary, Timeline};
use crate::analyzers::tips::{self, TipCheck, TipsReport, WindowTips};
use crate::analyzers::trend::{self, TrendReport, Windows};
use crate::analyzers::unused::UnusedReport;
use crate::budgets;
use crate::cli_tools::{self, CliTools};
use crate::env::Env;
use crate::export::{self, csv as csv_export};
use crate::inventory::{self, Duplicate};
use crate::model::SessionEvents;
use crate::model::Source;
use crate::pipeline;
use crate::prices::{self, PriceTable};
use crate::report::Report;
use crate::since::{parse_window, window_start};
use crate::tokens::CharsPerToken;
use crate::zone::{self, Zone};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

/// Where the data comes from: the home directory and the adapters.
pub struct Context {
    pub env: Env,
    pub registry: Registry,
}

impl Context {
    pub fn system() -> Result<Context, String> {
        let env = Env::from_system()
            .ok_or("cannot determine the home directory (HOME or USERPROFILE)")?;
        Ok(Context {
            env,
            // Every view asks for its own analysis; they share the sessions read for
            // the same filters for a few minutes. Refresh forgets them.
            registry: default_registry().with_cache(Duration::from_secs(300)),
        })
    }
}

/// The filter bar of the application.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Filters {
    /// A duration (`30d`, `12h`, `4w`), a date or an RFC 3339 instant.
    pub since: Option<String>,
    /// The end of the period (exclusive), in the same forms as `since`.
    pub until: Option<String>,
    /// IANA name of the zone of dates and days; empty means the zone of the system.
    pub tz: Option<String>,
    /// Source ids (`claude-code`, `opencode`, ...); empty means all.
    pub sources: Vec<String>,
    /// Only sessions that ran in this directory or below it.
    pub project: Option<PathBuf>,
    /// Only sessions with one of these ids; empty means all.
    pub session: Vec<String>,
    /// Only sessions that started a run of one of these roles (the keys of the efficiency roles
    /// table); empty means all. Applies to cost, efficiency, flow, compare and resources.
    pub roles: Vec<String>,
}

/// Length in days of the period the unused view and the trend look at when no `since` is given.
pub const DEFAULT_PERIOD_DAYS: u32 = 30;

/// The former name of [`DEFAULT_PERIOD_DAYS`].
#[deprecated(note = "use DEFAULT_PERIOD_DAYS")]
pub const DEFAULT_UNUSED_DAYS: u32 = DEFAULT_PERIOD_DAYS;

/// What [`Filters`] select, with the zone resolved once for the whole analysis.
#[derive(Debug)]
pub struct Selection {
    pub filter: SessionFilter,
    pub sources: Vec<Source>,
    pub tz: TimeZone,
    /// Set if the zone of the system could not be read; every answer carries it in its errors.
    pub warning: Option<String>,
}

impl Filters {
    fn resolve(&self, now: Timestamp) -> Result<Selection, String> {
        self.resolve_named(now, ("since", "until", "tz"))
    }

    /// The zone of `tz`, or of the system; `label` starts the error for an unknown name.
    pub fn zone(&self, label: &str) -> Result<Zone, String> {
        zone::resolve(self.tz.as_deref(), label)
    }

    /// Like the resolution every analysis does, with the labels `names` (`since`, `until`, `tz`) in the
    /// errors about the two bounds and the zone; a command line passes `--since`, `--until` and `--tz`.
    pub fn resolve_named(
        &self,
        now: Timestamp,
        names: (&str, &str, &str),
    ) -> Result<Selection, String> {
        let Zone { tz, warning } = self.zone(names.2)?;
        // Relative periods count from a five-minute step, so that the views asking one
        // after the other share the sessions the registry cache holds for that selection.
        let now = Timestamp::from_second(now.as_second() - now.as_second().rem_euclid(300))
            .unwrap_or(now);
        // Both bounds count from the same rounded `now`, so `until` steps with `since`.
        let (since, until) = parse_window(
            self.since.as_deref(),
            self.until.as_deref(),
            now,
            &tz,
            (names.0, names.1),
        )?;
        let (filter, sources) = self.without_period()?;
        Ok(Selection {
            filter: SessionFilter {
                since,
                until,
                ..filter
            },
            sources,
            tz,
            warning,
        })
    }

    /// The project and the session ids as a filter without a period, and the sources.
    fn without_period(&self) -> Result<(SessionFilter, Vec<Source>), String> {
        let mut sources = Vec::new();
        for id in &self.sources {
            sources.push(Source::from_id(id).ok_or_else(|| format!("unknown source `{id}`"))?);
        }
        let filter = SessionFilter {
            since: None,
            until: None,
            project: self.project.clone().filter(|p| !p.as_os_str().is_empty()),
            session: self
                .session
                .iter()
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .collect(),
        };
        Ok((filter, sources))
    }
}

/// A result plus what went wrong while reading the sessions.
#[derive(Debug, Serialize)]
pub struct Answer<T> {
    /// The version of the layout of `data` (`report::SCHEMA_VERSION`): raised when a field of a report is
    /// renamed, removed or retyped, not when one is added.
    pub schema_version: u32,
    pub data: T,
    pub warnings: u64,
    pub errors: Vec<String>,
}

fn answer<T>(data: T, warnings: u64, errors: Vec<String>) -> Result<Answer<T>, String> {
    Ok(Answer {
        schema_version: crate::report::SCHEMA_VERSION,
        data,
        warnings,
        errors,
    })
}

/// Forgets the sessions read so far, so the next analysis reads the files again.
pub fn refresh(ctx: &Context) -> Result<Answer<()>, String> {
    ctx.registry.clear_cache();
    answer((), 0, Vec::new())
}

/// Whether the command line tools are in `~/.local/bin`, or on Windows whether `bin_dir` is on the user
/// `PATH` (writes nothing). `bin_dir` is the directory of the binaries shipped with the application (the
/// directory of its executable).
pub fn cli_tools_status(ctx: &Context, bin_dir: &Path) -> Result<Answer<CliTools>, String> {
    let data = cli_tools::status(&ctx.env, bin_dir);
    let errors = data.errors();
    answer(data, 0, errors)
}

/// Links (or, in an AppImage, copies) the command line tools into `~/.local/bin`, on the user's click;
/// on Windows adds `bin_dir` to the user `PATH` (ADR 0008). An error where the action is not offered
/// (Linux packages): nothing is written there.
pub fn install_cli_tools(ctx: &Context, bin_dir: &Path) -> Result<Answer<CliTools>, String> {
    if !cli_tools::offered(&ctx.env) {
        return Err(cli_tools::not_offered_reason(&ctx.env).to_string());
    }
    let data = cli_tools::install(&ctx.env, bin_dir);
    let errors = data.errors();
    answer(data, 0, errors)
}

/// Removes the links (or copies) [`install_cli_tools`] made; anything else in `~/.local/bin` stays. On
/// Windows removes the `bin_dir` entry from the user `PATH`. An error where the action is not offered,
/// like [`install_cli_tools`].
pub fn remove_cli_tools(ctx: &Context, bin_dir: &Path) -> Result<Answer<CliTools>, String> {
    if !cli_tools::offered(&ctx.env) {
        return Err(cli_tools::not_offered_reason(&ctx.env).to_string());
    }
    let data = cli_tools::remove(&ctx.env, bin_dir);
    let errors = data.errors();
    answer(data, 0, errors)
}

#[derive(Debug, Serialize)]
pub struct SourceOverview {
    pub source: Source,
    pub found: bool,
    pub roots: Vec<PathBuf>,
    pub note: Option<String>,
    pub sessions: u64,
    pub events: u64,
    pub warnings: u64,
    pub errors: Vec<String>,
}

pub fn overview(ctx: &Context, f: &Filters) -> Result<Answer<Vec<SourceOverview>>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    // One read of all selected sources (shared with the other views through the
    // registry cache), then counted per source.
    let mut rows: Vec<SourceOverview> = ctx
        .registry
        .detect_all(&ctx.env)
        .into_iter()
        .filter(|(source, _)| only.is_empty() || only.contains(source))
        .map(|(source, d)| SourceOverview {
            source,
            found: d.found,
            roots: d.roots,
            note: d.note,
            sessions: 0,
            events: 0,
            warnings: 0,
            errors: Vec::new(),
        })
        .collect();
    let mut errors = Vec::new();
    let period = filter.period();
    for r in ctx.registry.sessions(&ctx.env, &filter, &only) {
        match r {
            Ok(se) => {
                if let Some(row) = rows.iter_mut().find(|row| row.source == se.session.source) {
                    let (sessions, events) = pipeline::source_counts(&period, &se);
                    row.sessions += sessions;
                    row.events += events;
                    row.warnings += se.warnings.len() as u64;
                }
            }
            Err(e) => errors.push(e.to_string()),
        }
    }
    let warnings = rows.iter().map(|r| r.warnings).sum();
    errors.extend(warning);
    answer(rows, warnings, errors)
}

#[derive(Debug, Serialize)]
pub struct SkillsData {
    pub report: SkillReport,
    pub installed_skills: usize,
    pub duplicates: Vec<Duplicate>,
}

pub fn skills(ctx: &Context, f: &Filters) -> Result<Answer<SkillsData>, String> {
    let Selection {
        filter,
        sources: only,
        tz,
        warning,
    } = f.resolve(Timestamp::now())?;
    let run = pipeline::skill_run(&ctx.registry, &ctx.env, &filter, &only, &CharsPerToken, &tz);
    let data = SkillsData {
        installed_skills: run.inventory.skills.len(),
        duplicates: run.inventory.duplicates,
        report: run.report,
    };
    let mut errors = run.errors;
    errors.extend(warning);
    answer(data, run.warnings, errors)
}

pub fn advice(ctx: &Context, f: &Filters) -> Result<Answer<AdviceReport>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    // Advice only ranks by price: a broken price file falls back to the bundled table (fail soft).
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    let mut run = pipeline::advice_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &CharsPerToken,
        &prices,
    );
    run.errors.extend(price_warning);
    run.errors.extend(warning);
    answer(run.report, run.warnings, run.errors)
}

/// The few advice findings that pay most (at most `limit`), computed from the same run as [`advice`].
pub fn tips(ctx: &Context, f: &Filters, limit: usize) -> Result<Answer<TipsReport>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    let mut run = pipeline::advice_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &CharsPerToken,
        &prices,
    );
    run.errors.extend(price_warning);
    run.errors.extend(warning);
    let report = tips::tips(
        &run.report,
        &run.skills,
        run.period_cost_usd,
        run.weighted_tokens,
        limit,
    );
    answer(report, run.warnings, run.errors)
}

/// Did a change pay off: the tips of the window before `changed_at` next to the same findings in the
/// window `[changed_at, until)` after it (`until` of the filters, default now). The window before has the
/// length of the one after; both are read once. `since` of the filters is ignored (the date defines the
/// windows) and says so in the errors. A date in the future, or an after window shorter than a day, is an
/// error. `changed_at` takes the forms of `since`.
pub fn tips_check(
    ctx: &Context,
    f: &Filters,
    changed_at: &str,
    limit: usize,
) -> Result<Answer<TipCheck>, String> {
    tips_check_at(ctx, f, changed_at, limit, Timestamp::now())
}

fn window_tips(r: &pipeline::AdviceRun) -> WindowTips<'_> {
    WindowTips {
        advice: &r.report,
        skills: &r.skills,
        period_cost_usd: r.period_cost_usd,
        weighted_tokens: r.weighted_tokens,
        requests: r.requests,
    }
}

/// The shortest window after the date a check accepts.
const MIN_CHECK_SECONDS: i64 = 86_400;

fn tips_check_at(
    ctx: &Context,
    f: &Filters,
    changed_at: &str,
    limit: usize,
    now: Timestamp,
) -> Result<Answer<TipCheck>, String> {
    let tz = f.zone("tz")?.tz;
    let changed =
        crate::since::parse_since(changed_at, now, &tz).map_err(|e| format!("changed_at: {e}"))?;
    if changed > now {
        return Err(format!("changed_at ({changed}) is in the future"));
    }
    let resolved = f.resolve(now)?.filter;
    let step =
        Timestamp::from_second(now.as_second() - now.as_second().rem_euclid(300)).unwrap_or(now);
    let until = resolved.until.unwrap_or(step);
    let len = until.as_second() - changed.as_second();
    if len < MIN_CHECK_SECONDS {
        return Err(format!(
            "the window after changed_at ({changed}..{until}) is shorter than 1 day"
        ));
    }
    let before_start = Timestamp::from_second(changed.as_second() - len)
        .map_err(|e| format!("the window before changed_at starts out of range: {e}"))?;
    let mut window_filters = f.clone();
    window_filters.since = Some(changed.to_string());
    let (windows, after, before, warnings, mut errors) =
        windows_at(ctx, &window_filters, Some((before_start, changed)), now)?;
    if f.since.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        errors.push("since is ignored: changed_at defines the windows".into());
    }
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    errors.extend(price_warning);
    let run = |sessions: &[SessionEvents], window: &trend::Window| {
        pipeline::advice_run_from(
            &ctx.env,
            sessions,
            &window.period(),
            Vec::new(),
            &CharsPerToken,
            &prices,
        )
    };
    let (before_run, after_run) = (
        run(&before, &windows.against),
        run(&after, &windows.current),
    );
    let report = tips::check(
        &window_tips(&before_run),
        &window_tips(&after_run),
        windows,
        limit,
    );
    answer(report, warnings, errors)
}

pub fn context(ctx: &Context, f: &Filters) -> Result<Answer<ContextReport>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let run = pipeline::context_run(&ctx.registry, &ctx.env, &filter, &only, &CharsPerToken);
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

/// Defaults to the last [`DEFAULT_PERIOD_DAYS`] days if the filter has no period.
pub fn unused(ctx: &Context, f: &Filters) -> Result<Answer<UnusedReport>, String> {
    let now = Timestamp::now();
    let Selection {
        filter,
        sources: only,
        tz,
        warning,
    } = f.resolve(now)?;
    let filter = with_unused_window(filter, DEFAULT_PERIOD_DAYS, now, &tz)?;
    let run = pipeline::unused_run(&ctx.registry, &ctx.env, &filter, &only, &CharsPerToken);
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

/// Gives a filter without `since` the start of a period of `days` days that ends at its `until`, or now.
pub fn with_unused_window(
    mut filter: SessionFilter,
    days: u32,
    now: Timestamp,
    tz: &TimeZone,
) -> Result<SessionFilter, String> {
    if filter.since.is_none() {
        filter.since = Some(window_start(days, filter.until, now, tz)?);
    }
    Ok(filter)
}

/// The two windows of a trend and the sessions of each, read once.
pub type WindowsRead = (
    Windows,
    Vec<SessionEvents>,
    Vec<SessionEvents>,
    u64,
    Vec<String>,
);

/// Plans the current window and its comparison window from the filter (see [`trend::plan`]), reads the
/// sessions **once** with a filter that spans both and splits them ([`trend::split`]). Returns the
/// windows (with their session counts), the whole sessions of the current and of the comparison window
/// (a session can be in both), the warnings and the read errors.
pub fn windows(
    ctx: &Context,
    f: &Filters,
    against: Option<(Timestamp, Timestamp)>,
) -> Result<WindowsRead, String> {
    windows_at(ctx, f, against, Timestamp::now())
}

fn windows_at(
    ctx: &Context,
    f: &Filters,
    against: Option<(Timestamp, Timestamp)>,
    now: Timestamp,
) -> Result<WindowsRead, String> {
    let Selection {
        filter,
        sources: only,
        tz,
        warning,
    } = f.resolve(now)?;
    // `resolve` counts relative bounds from a five-minute step; an open end does too.
    let step =
        Timestamp::from_second(now.as_second() - now.as_second().rem_euclid(300)).unwrap_or(now);
    let mut windows = trend::plan(
        filter.since,
        filter.until,
        step,
        DEFAULT_PERIOD_DAYS,
        against,
        &tz,
    )?;
    let span = SessionFilter {
        since: Some(windows.current.since.min(windows.against.since)),
        until: Some(windows.current.until.max(windows.against.until)),
        ..filter
    };
    let (mut sessions, mut errors) = pipeline::read_sessions(&ctx.registry, &ctx.env, &span, &only);
    errors.extend(warning);
    let warnings = sessions.iter().map(|s| s.warnings.len() as u64).sum();
    pipeline::retain_roles(&mut sessions, &f.roles);
    let (current, compared) = trend::split(sessions, &mut windows);
    Ok((windows, current, compared, warnings, errors))
}

/// The comparison window from `SINCE..UNTIL` (see [`crate::since::parse_against`]), counted from now;
/// `name` labels the errors (`against`, `--against`), and its dates are read in `tz`.
pub fn parse_against(
    text: &str,
    name: &str,
    tz: &TimeZone,
) -> Result<(Timestamp, Timestamp), String> {
    crate::since::parse_against(text, Timestamp::now(), tz, name)
}

/// The period against the window before it (or `against`), with the deltas of the figures.
pub fn trend(
    ctx: &Context,
    f: &Filters,
    against: Option<(Timestamp, Timestamp)>,
) -> Result<Answer<TrendReport>, String> {
    let prices = load_prices(ctx)?;
    let (windows, current, compared, warnings, errors) = windows(ctx, f, against)?;
    let projects: std::collections::BTreeSet<PathBuf> = current
        .iter()
        .chain(&compared)
        .filter_map(|s| s.session.project_dir.clone())
        .collect();
    let projects: Vec<PathBuf> = projects.into_iter().collect();
    let inventory = inventory::scan(&inventory::locations(&ctx.env, &projects), &CharsPerToken);
    let report = trend::analyze(
        windows,
        &current,
        &compared,
        &inventory,
        &prices,
        &CharsPerToken,
    );
    answer(report, warnings, errors)
}

#[derive(Debug, Serialize)]
pub struct FlowData {
    pub growth: GrowthReport,
    pub errors: ErrorReport,
    pub hooks: HooksReport,
    /// Which agent or skill started which, over the period.
    pub calls: crate::analyzers::calls::CallGraph,
}

pub fn flow(ctx: &Context, f: &Filters) -> Result<Answer<FlowData>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    // A broken price file must not hide the flow: the bundled prices and windows are used.
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    let mut run = pipeline::flow_run(&ctx.registry, &ctx.env, &filter, &only, &f.roles, &prices);
    run.errors.extend(price_warning);
    run.errors.extend(warning);
    let data = FlowData {
        growth: run.growth,
        errors: run.tool_errors,
        hooks: run.hooks,
        calls: run.calls,
    };
    answer(data, run.warnings, run.errors)
}

fn load_prices(ctx: &Context) -> Result<PriceTable, String> {
    prices::load(&ctx.env, None).map_err(|e| format!("cannot load prices: {e}"))
}

#[derive(Debug, Serialize)]
pub struct CostData {
    pub report: CostReport,
    pub what_if: Option<WhatIfReport>,
    /// Set if `without` named items.
    pub without: Option<WithoutReport>,
}

/// `by` is `model`, `project`, `branch`, `issue`, `session` or `day`; `what_if` is a model id prefix;
/// `without` lists `KIND:NAME` items whose listing is priced out of the requests.
pub fn cost(
    ctx: &Context,
    f: &Filters,
    by: &str,
    what_if: Option<&str>,
    without: &[String],
) -> Result<Answer<CostData>, String> {
    let group = match by {
        "model" => Grouping::Model,
        "project" => Grouping::Project,
        "branch" => Grouping::Branch,
        "issue" => Grouping::Issue,
        "session" => Grouping::Session,
        "day" => Grouping::Day,
        other => return Err(format!("unknown grouping `{other}`")),
    };
    let Selection {
        filter,
        sources: only,
        tz,
        warning,
    } = f.resolve(Timestamp::now())?;
    let prices = load_prices(ctx)?;
    let what_if = what_if.map(str::trim).filter(|m| !m.is_empty());
    if let Some(model) = what_if
        && prices.lookup(model).is_none()
    {
        return Err(format!("no price for the what-if model `{model}`"));
    }
    let without = cost_without::parse_items(without)?;
    let run = pipeline::cost_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &f.roles,
        &prices,
        group,
        what_if,
        &without,
        &tz,
    );
    let data = CostData {
        report: run.report,
        what_if: run.what_if,
        without: run.without,
    };
    let mut errors = run.errors;
    errors.extend(warning);
    answer(data, run.warnings, errors)
}

/// How much of each budget of the user file ([`budgets::user_file`]) the current day, week or month has
/// used. `tz` is the IANA name of the zone the windows start in; empty means the zone of the system.
pub fn budget(ctx: &Context, tz: Option<&str>) -> Result<Answer<BudgetReport>, String> {
    budget_at(ctx, tz, Timestamp::now())
}

/// [`budget`] for the windows at `now`.
pub fn budget_at(
    ctx: &Context,
    tz: Option<&str>,
    now: Timestamp,
) -> Result<Answer<BudgetReport>, String> {
    let Zone { tz, warning } = zone::resolve(tz, "tz")?;
    let budgets = budgets::load(&ctx.env).map_err(|e| format!("cannot load budgets: {e}"))?;
    if budgets.is_empty() {
        // Neither a price file nor the zone matters to a user without a budget.
        return answer(BudgetReport::default(), 0, Vec::new());
    }
    let prices = load_prices(ctx)?;
    let run = pipeline::budget_run(&ctx.registry, &ctx.env, &budgets, &prices, &tz, now)?;
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

/// Peak memory and CPU time of the sessions the resource samples of poimen are tied to, grouped by
/// `by` (`session`, `project`, `branch` or `issue`), and the `top` commands by peak memory (0: all).
pub fn resources(
    ctx: &Context,
    f: &Filters,
    by: &str,
    top: usize,
) -> Result<Answer<ResourceReport>, String> {
    let group = match by {
        "session" => Grouping::Session,
        "project" => Grouping::Project,
        "branch" => Grouping::Branch,
        "issue" => Grouping::Issue,
        other => return Err(format!("unknown grouping `{other}`")),
    };
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let run = pipeline::resource_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &f.roles,
        group,
        top,
    );
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

/// `by` is `session`, `project` or `source`.
pub fn efficiency(
    ctx: &Context,
    f: &Filters,
    by: &str,
) -> Result<Answer<EfficiencyReport>, String> {
    let cache_by = match by {
        "session" => CacheBy::Session,
        "project" => CacheBy::Project,
        "source" => CacheBy::Source,
        other => return Err(format!("unknown grouping `{other}`")),
    };
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let prices = load_prices(ctx)?;
    let run = pipeline::efficiency_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &f.roles,
        &prices,
        cache_by,
    );
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

pub fn compare(ctx: &Context, f: &Filters) -> Result<Answer<CompareReport>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let run = pipeline::compare_run(
        &ctx.registry,
        &ctx.env,
        &filter,
        &only,
        &f.roles,
        &CharsPerToken,
    );
    let mut errors = run.errors;
    errors.extend(warning);
    answer(run.report, run.warnings, errors)
}

pub fn sessions(ctx: &Context, f: &Filters) -> Result<Answer<Vec<SessionSummary>>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = f.resolve(Timestamp::now())?;
    let (list, mut errors) = pipeline::session_list(&ctx.registry, &ctx.env, &filter, &only);
    errors.extend(warning);
    answer(list, 0, errors)
}

/// The sessions whose last recorded event lies in the last `minutes` minutes (1 to 1440), the most
/// recent first, with their figures so far. The files are read at the moment of the call: the cache of
/// the registry is neither used nor filled. Of the filters only `sources`, `project` and `session`
/// apply. A price file that cannot be read gives the bundled prices and an error in the answer.
pub fn live(ctx: &Context, f: &Filters, minutes: u32) -> Result<Answer<LiveReport>, String> {
    live_at(ctx, f, minutes, Timestamp::now())
}

/// [`live`] for the minutes before `now`.
pub fn live_at(
    ctx: &Context,
    f: &Filters,
    minutes: u32,
    now: Timestamp,
) -> Result<Answer<LiveReport>, String> {
    let since = live::window_start(minutes, now)?;
    let (filter, only) = f.without_period()?;
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    let run = pipeline::live_run(&ctx.registry, &ctx.env, filter, &only, &prices, since, now);
    let mut errors = run.errors;
    errors.extend(price_warning);
    answer(run.report, run.warnings, errors)
}

/// The current session with its figures so far, or `None` if there is none. With a session id in
/// `f` that session is taken, whatever its directory or age; else the most recently active one of
/// `directory` (it, or one above it up to the root of its git working tree) with activity in the last
/// 24 hours, or since `since`. Of the other filters only `sources` applies; `tz` is that of a date in
/// `since`. The files are read at the moment of the call, as for [`live`]. More than one id, or an id
/// that several of the sources have, is an error.
pub fn status(
    ctx: &Context,
    f: &Filters,
    directory: &Path,
) -> Result<Answer<Option<LiveSession>>, String> {
    status_at(ctx, f, directory, Timestamp::now())
}

/// [`status`] as it is at `now`.
pub fn status_at(
    ctx: &Context,
    f: &Filters,
    directory: &Path,
    now: Timestamp,
) -> Result<Answer<Option<LiveSession>>, String> {
    let Selection {
        filter,
        sources: only,
        tz: _,
        warning,
    } = Filters {
        until: None,
        project: None,
        ..f.clone()
    }
    .resolve(now)?;
    let of = match filter.session.as_slice() {
        [] => pipeline::StatusOf::Directory {
            directory,
            since: filter.since,
        },
        [id] => pipeline::StatusOf::Session(id),
        _ => return Err("the status is that of one session: name one id".into()),
    };
    let (prices, price_warning) = prices::load_or_bundled(&ctx.env, None);
    let run = pipeline::status_run(&ctx.registry, &ctx.env, of, &only, &prices, now)?;
    let mut errors = run.errors;
    errors.extend(price_warning);
    errors.extend(warning);
    answer(run.session, run.warnings, errors)
}

pub fn timeline(
    ctx: &Context,
    f: &Filters,
    source: &str,
    id: &str,
) -> Result<Answer<Timeline>, String> {
    let source = Source::from_id(source).ok_or_else(|| format!("unknown source `{source}`"))?;
    let Selection {
        filter, warning, ..
    } = f.resolve(Timestamp::now())?;
    let prices = load_prices(ctx)?;
    let timeline =
        pipeline::session_timeline(&ctx.registry, &ctx.env, &filter, source, id, &prices)
            .ok_or_else(|| format!("session `{id}` not found"))?;
    answer(timeline, 0, warning.into_iter().collect())
}

/// The call tree of one session (the session and source as for [`timeline`]).
pub fn call_tree(
    ctx: &Context,
    f: &Filters,
    source: &str,
    id: &str,
) -> Result<Answer<CallTree>, String> {
    let source = Source::from_id(source).ok_or_else(|| format!("unknown source `{source}`"))?;
    let Selection {
        filter, warning, ..
    } = f.resolve(Timestamp::now())?;
    let prices = load_prices(ctx)?;
    let tree =
        pipeline::session_call_tree(&ctx.registry, &ctx.env, &filter, &[source], id, &prices)?;
    answer(tree, 0, warning.into_iter().collect())
}

/// The options of the views that have them, as the views pass them to their analysis.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportOptions {
    /// Grouping of the cost (`model`, ...), efficiency and resources (`session`, ...) views.
    pub by: Option<String>,
    /// The what-if model of the cost view.
    pub what_if: Option<String>,
    /// The `KIND:NAME` items of the cost view's `without`.
    pub without: Vec<String>,
    /// The unused view lists items that have been used too, like `--all`.
    pub all: Option<bool>,
    /// The tab of the flow view (`growth`, `errors`, `hooks` or `calls`) or the table of the efficiency
    /// view (`cache` or `roles`).
    pub section: Option<String>,
    /// The source of the session of the `call-tree` view.
    pub source: Option<String>,
    /// The id of the session of the `call-tree` view.
    pub session: Option<String>,
}

/// A file made from an analysis, not yet written.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub content: String,
    /// A file name that says what is in it, for the save dialog.
    pub suggested_name: String,
    pub warnings: u64,
    pub errors: Vec<String>,
}

fn csv_file(
    view: &str,
    f: &Filters,
    content: Result<String, csv_export::CsvError>,
    warnings: u64,
    errors: Vec<String>,
) -> Result<Export, String> {
    Ok(Export {
        content: content.map_err(|e| e.to_string())?,
        suggested_name: file_name(view, "csv", f.tz.as_deref()),
        warnings,
        errors,
    })
}

fn json_of<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| format!("cannot write the JSON: {e}"))
}

fn exported<T: Serialize>(
    view: &str,
    format: &str,
    f: &Filters,
    answer: Answer<T>,
) -> Result<Export, String> {
    Ok(Export {
        content: json_of(&answer.data)?,
        suggested_name: file_name(view, format, f.tz.as_deref()),
        warnings: answer.warnings,
        errors: answer.errors,
    })
}

/// The suggested name of an export, for the save dialog.
pub fn export_file_name(view: &str, format: &str, tz: Option<&str>) -> String {
    let view = if view == "skills" && format == "html" {
        "report"
    } else {
        view
    };
    file_name(view, format, tz)
}

/// The time zones [`Filters::tz`] accepts.
pub fn time_zones() -> Vec<String> {
    zone::names()
}

fn file_name(view: &str, format: &str, tz: Option<&str>) -> String {
    // The day of the zone `tz`, or of the system's; an unknown or unreadable zone falls back, and the
    // export itself says so.
    let tz = zone::resolve(tz, "tz")
        .or_else(|_| zone::resolve(None, "tz"))
        .map_or(TimeZone::UTC, |z| z.tz);
    let day = zone::day(Timestamp::now(), &tz);
    format!("agentlens-{view}-{day}.{format}")
}

/// Runs the analysis of `view` with the same filters and options as the view and returns it in
/// `format`: `csv` for the views whose CLI command has `--format csv` (the same columns), `json` for every view (what `--format json` of the CLI prints, for flow and cost the
/// whole data of the view; for `call-tree` what `flow --section calls --session` prints) and `html` for the skills view (the file of `agentlens report`).
pub fn export(
    ctx: &Context,
    view: &str,
    format: &str,
    f: &Filters,
    options: &ExportOptions,
) -> Result<Export, String> {
    match (view, format) {
        ("skills", "json") => {
            let Selection {
                filter,
                sources: only,
                tz,
                warning,
            } = f.resolve(Timestamp::now())?;
            let mut run =
                pipeline::skill_run(&ctx.registry, &ctx.env, &filter, &only, &CharsPerToken, &tz);
            run.errors.extend(warning);
            Ok(Export {
                content: json_of(&run.report)?,
                suggested_name: file_name(view, format, f.tz.as_deref()),
                warnings: run.warnings,
                errors: run.errors,
            })
        }
        ("skills", "html") => {
            let now = Timestamp::now();
            let Selection {
                filter,
                sources: only,
                tz,
                warning,
            } = f.resolve(now)?;
            let mut run =
                pipeline::skill_run(&ctx.registry, &ctx.env, &filter, &only, &CharsPerToken, &tz);
            run.errors.extend(warning);
            let (warnings, errors) = (run.warnings, run.errors.clone());
            let report = Report::from_skill_run(run, &filter, &only, now, &tz);
            let content = export::render_html(&report)
                .map_err(|e| format!("cannot write the report: {e}"))?;
            Ok(Export {
                content,
                suggested_name: file_name("report", format, f.tz.as_deref()),
                warnings,
                errors,
            })
        }
        (_, "html") => Err("only the skills view can be exported as HTML".into()),
        ("advice", "json") => exported(view, format, f, advice(ctx, f)?),
        ("advice", "csv") => {
            let a = advice(ctx, f)?;
            csv_file(view, f, csv_export::advice(&a.data), a.warnings, a.errors)
        }
        ("tips", "json") => exported(view, format, f, tips(ctx, f, tips::DEFAULT_LIMIT)?),
        ("tips", "csv") => {
            let a = tips(ctx, f, tips::DEFAULT_LIMIT)?;
            csv_file(view, f, csv_export::tips(&a.data), a.warnings, a.errors)
        }
        ("skills", "csv") => {
            let a = skills(ctx, f)?;
            let mut list: Vec<_> = a.data.report.skills.iter().collect();
            list.sort_by(|x, y| {
                y.overhead_tokens()
                    .cmp(&x.overhead_tokens())
                    .then_with(|| x.name.cmp(&y.name))
            });
            csv_file(view, f, csv_export::skills(&list), a.warnings, a.errors)
        }
        ("context", "csv") => {
            let a = context(ctx, f)?;
            let rows: Vec<_> = a.data.rows.iter().collect();
            csv_file(view, f, csv_export::context(&rows), a.warnings, a.errors)
        }
        ("unused", "csv") => {
            let a = unused(ctx, f)?;
            let all = options.all.unwrap_or(false);
            let items: Vec<_> = a
                .data
                .items
                .iter()
                .filter(|i| all || i.is_unused())
                .collect();
            csv_file(view, f, csv_export::unused(&items), a.warnings, a.errors)
        }
        ("compare", "csv") => {
            let a = compare(ctx, f)?;
            csv_file(
                view,
                f,
                csv_export::compare(&a.data.sources),
                a.warnings,
                a.errors,
            )
        }
        ("cost", "csv") => {
            let by = options.by.as_deref().unwrap_or("model");
            let a = cost(ctx, f, by, options.what_if.as_deref(), &options.without)?;
            let content = match (&a.data.without, &a.data.what_if) {
                (Some(w), _) => csv_export::without(w),
                (None, Some(w)) => csv_export::what_if(w),
                (None, None) => csv_export::cost(&a.data.report.rows, by),
            };
            csv_file(view, f, content, a.warnings, a.errors)
        }
        ("efficiency", "csv") => {
            let by = options.by.as_deref().unwrap_or("session");
            let a = efficiency(ctx, f, by)?;
            let content = match options.section.as_deref().unwrap_or("cache") {
                "cache" => csv_export::cache(&a.data.cache),
                "roles" => csv_export::roles(&a.data.roles),
                other => return Err(format!("unknown section `{other}`")),
            };
            csv_file(view, f, content, a.warnings, a.errors)
        }
        ("resources", "csv") => {
            let by = options.by.as_deref().unwrap_or("session");
            let a = resources(ctx, f, by, resources::DEFAULT_TOP)?;
            let rows: Vec<_> = a.data.rows.iter().collect();
            let content = csv_export::resources(&rows);
            csv_file(view, f, content, a.warnings, a.errors)
        }
        ("flow", "csv") => {
            let a = flow(ctx, f)?;
            let content = match options.section.as_deref().unwrap_or("growth") {
                "growth" => csv_export::growth(&a.data.growth.sessions),
                "errors" => csv_export::errors(&a.data.errors.tools),
                "hooks" => csv_export::hooks(&a.data.hooks.hooks),
                "calls" => csv_export::calls(&a.data.calls.edges),
                other => return Err(format!("unknown section `{other}`")),
            };
            csv_file(view, f, content, a.warnings, a.errors)
        }
        (view, "csv") => Err(format!("the view `{view}` cannot be exported as CSV")),
        ("overview", "json") => exported(view, format, f, overview(ctx, f)?),
        ("context", "json") => exported(view, format, f, context(ctx, f)?),
        ("unused", "json") => exported(view, format, f, unused(ctx, f)?),
        ("flow", "json") => exported(view, format, f, flow(ctx, f)?),
        ("call-tree", "json") => {
            let (Some(source), Some(id)) = (&options.source, &options.session) else {
                return Err("choose a session to export its call tree".into());
            };
            let a = call_tree(ctx, f, source, id)?;
            Ok(Export {
                content: json_of(&serde_json::json!({ "call_tree": a.data }))?,
                suggested_name: file_name(view, format, f.tz.as_deref()),
                warnings: a.warnings,
                errors: a.errors,
            })
        }
        ("compare", "json") => exported(view, format, f, compare(ctx, f)?),
        ("cost", "json") => {
            let by = options.by.as_deref().unwrap_or("model");
            exported(
                view,
                format,
                f,
                cost(ctx, f, by, options.what_if.as_deref(), &options.without)?,
            )
        }
        ("efficiency", "json") => {
            let by = options.by.as_deref().unwrap_or("session");
            exported(view, format, f, efficiency(ctx, f, by)?)
        }
        ("resources", "json") => {
            let by = options.by.as_deref().unwrap_or("session");
            exported(
                view,
                format,
                f,
                resources(ctx, f, by, resources::DEFAULT_TOP)?,
            )
        }
        (view, "json") => Err(format!("the view `{view}` cannot be exported")),
        (_, other) => Err(format!("unknown format `{other}`")),
    }
}

/// What [`export_to`] wrote.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    pub path: String,
    pub bytes: usize,
    pub warnings: u64,
    pub errors: Vec<String>,
}

/// [`export`], written to `path`: the file the user chose in the save dialog. Nothing is written
/// without a path, and only that one file.
pub fn export_to(
    ctx: &Context,
    view: &str,
    format: &str,
    f: &Filters,
    options: &ExportOptions,
    path: String,
) -> Result<Exported, String> {
    if path.trim().is_empty() {
        return Err("no file was chosen".into());
    }
    let file = export(ctx, view, format, f, options)?;
    std::fs::write(&path, &file.content).map_err(|e| format!("cannot write {path}: {e}"))?;
    Ok(Exported {
        path,
        bytes: file.content.len(),
        warnings: file.warnings,
        errors: file.errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        "2026-10-10T12:03:20Z".parse().unwrap()
    }

    fn filters(since: Option<&str>, until: Option<&str>) -> Filters {
        Filters {
            since: since.map(Into::into),
            until: until.map(Into::into),
            tz: Some("UTC".into()),
            ..Filters::default()
        }
    }

    fn bounds(f: &Filters) -> (Option<String>, Option<String>) {
        let filter = f.resolve(now()).unwrap().filter;
        (
            filter.since.map(|t| t.to_string()),
            filter.until.map(|t| t.to_string()),
        )
    }

    #[test]
    fn an_export_is_named_after_the_day_of_the_chosen_zone() {
        // 25 hours apart: never the same day.
        let east = export_file_name("skills", "json", Some("Pacific/Kiritimati"));
        let west = export_file_name("skills", "json", Some("Pacific/Pago_Pago"));
        assert!(east > west, "{east} {west}");
        // A zone the system does not know is the system's.
        assert_eq!(
            export_file_name("skills", "json", Some("Mars/Olympus")),
            export_file_name("skills", "json", None)
        );
    }

    #[test]
    fn tips_are_exportable_as_json_and_csv() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context {
            env: Env::for_home(dir.path()),
            registry: default_registry(),
        };
        let opts = ExportOptions::default();
        let csv = export(&ctx, "tips", "csv", &Filters::default(), &opts).unwrap();
        assert_eq!(
            csv.content.trim(),
            "rank,kind,target,saving_tokens,saving_usd,confidence,step"
        );
        assert!(csv.suggested_name.starts_with("agentlens-tips-"));
        let json = export(&ctx, "tips", "json", &Filters::default(), &opts).unwrap();
        assert!(
            json.content.contains("\"threshold\": 0.005"),
            "{}",
            json.content
        );
    }

    #[test]
    fn advice_does_not_fail_on_a_broken_price_file() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context {
            env: Env::for_home(dir.path()),
            registry: default_registry(),
        };
        let file = prices::user_file(&ctx.env);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ nope").unwrap();
        assert!(
            cost(&ctx, &Filters::default(), "model", None, &[]).is_err(),
            "cost fails hard"
        );
        let a = advice(&ctx, &Filters::default()).expect("advice falls back to the bundled prices");
        assert!(
            a.errors
                .iter()
                .any(|e| e.starts_with("cannot load prices: ")
                    && e.contains(&file.display().to_string())
                    && e.ends_with("; the bundled prices are used")),
            "{:?}",
            a.errors
        );
    }

    #[test]
    fn flow_does_not_fail_on_a_broken_price_file() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context {
            env: Env::for_home(dir.path()),
            registry: default_registry(),
        };
        let file = prices::user_file(&ctx.env);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ nope").unwrap();
        let a = flow(&ctx, &Filters::default()).expect("flow falls back to the bundled tables");
        assert!(
            a.errors
                .iter()
                .any(|e| e.starts_with("cannot load prices: ")),
            "{:?}",
            a.errors
        );
    }

    #[test]
    fn until_is_resolved_like_since() {
        assert_eq!(
            bounds(&filters(Some("2026-10-01"), Some("2026-10-08"))),
            (
                Some("2026-10-01T00:00:00Z".into()),
                Some("2026-10-08T00:00:00Z".into())
            )
        );
        assert_eq!(
            bounds(&filters(None, Some("2026-10-08T06:30:00Z"))),
            (None, Some("2026-10-08T06:30:00Z".into()))
        );
    }

    #[test]
    fn a_relative_until_counts_from_the_same_five_minute_step_as_since() {
        // 12:03:20 rounds down to 12:00:00 for both bounds.
        assert_eq!(
            bounds(&filters(Some("2d"), Some("1h"))),
            (
                Some("2026-10-08T12:00:00Z".into()),
                Some("2026-10-10T11:00:00Z".into())
            )
        );
    }

    #[test]
    fn an_empty_until_means_no_upper_bound() {
        assert_eq!(bounds(&filters(None, Some("  "))), (None, None));
        assert_eq!(bounds(&Filters::default()), (None, None));
    }

    #[test]
    fn until_not_after_since_is_an_error_naming_until() {
        for until in ["2026-10-01", "2026-09-30"] {
            let err = filters(Some("2026-10-01"), Some(until))
                .resolve(now())
                .unwrap_err();
            assert!(err.contains("until"), "{err}");
        }
    }

    #[test]
    fn an_unparsable_until_is_an_error_naming_until() {
        let err = filters(None, Some("soon")).resolve(now()).unwrap_err();
        assert!(
            err.contains("until") && err.contains("cannot parse"),
            "{err}"
        );
    }

    #[test]
    fn resolve_named_labels_the_errors_with_the_given_names() {
        let err = filters(Some("soon"), None)
            .resolve_named(now(), ("--since", "--until", "--tz"))
            .unwrap_err();
        assert!(err.starts_with("--since: cannot parse"), "{err}");
        let err = filters(Some("2026-10-02"), Some("2026-10-01"))
            .resolve_named(now(), ("--since", "--until", "--tz"))
            .unwrap_err();
        assert!(err.starts_with("--until ("), "{err}");
    }

    #[test]
    fn the_dates_of_the_filters_are_read_in_their_zone() {
        let mut f = filters(Some("2026-10-01"), Some("2026-10-08T00:00:00Z"));
        f.tz = Some("Europe/Zurich".into());
        assert_eq!(
            bounds(&f),
            (
                Some("2026-09-30T22:00:00Z".into()),
                Some("2026-10-08T00:00:00Z".into())
            )
        );
        f.tz = Some("Mars/Olympus".into());
        let err = f.resolve(now()).unwrap_err();
        assert!(err.starts_with("tz: unknown time zone"), "{err}");
    }

    #[test]
    fn an_unknown_source_is_an_error() {
        let f = Filters {
            sources: vec!["nope".into()],
            ..Filters::default()
        };
        assert_eq!(f.resolve(now()).unwrap_err(), "unknown source `nope`");
    }

    #[test]
    fn the_unused_window_defaults_to_the_shared_thirty_days_and_keeps_a_given_since() {
        assert_eq!(DEFAULT_PERIOD_DAYS, 30);
        let open = filters(None, None).resolve(now()).unwrap().filter;
        let w = with_unused_window(open, DEFAULT_PERIOD_DAYS, now(), &TimeZone::UTC).unwrap();
        assert_eq!(w.since.unwrap().to_string(), "2026-09-10T12:03:20Z");
        let given = filters(Some("2026-10-01"), None)
            .resolve(now())
            .unwrap()
            .filter;
        let w = with_unused_window(given, 7, now(), &TimeZone::UTC).unwrap();
        assert_eq!(w.since.unwrap().to_string(), "2026-10-01T00:00:00Z");
    }

    #[test]
    fn filters_deserialize_with_or_without_until() {
        let f: Filters =
            serde_json::from_str(r#"{"since":"7d","until":"1d","sources":[]}"#).unwrap();
        assert_eq!(f.until.as_deref(), Some("1d"));
        let f: Filters =
            serde_json::from_str(r#"{"since":"7d","sources":[],"project":null}"#).unwrap();
        assert_eq!(f.until, None);
        let f: Filters = serde_json::from_str(r#"{"until":null}"#).unwrap();
        assert_eq!(f.until, None);
    }

    /// A home with one Claude Code session on 2026-01-10 (long before any `now` of a test run).
    fn old_session_context() -> (tempfile::TempDir, Context) {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join(".claude/projects/-work-demo");
        std::fs::create_dir_all(&projects).unwrap();
        let line = |ts: &str, body: &str| format!("{{\"timestamp\":\"{ts}\",{body}}}\n");
        let text = line(
            "2026-01-10T10:00:00Z",
            r#""type":"user","sessionId":"old","cwd":"/work/demo","message":{"role":"user","content":"hi"}"#,
        );
        std::fs::write(projects.join("old.jsonl"), text).unwrap();
        let ctx = Context {
            env: Env::for_home(dir.path()),
            registry: default_registry(),
        };
        (dir, ctx)
    }

    #[test]
    fn efficiency_csv_export_follows_the_section() {
        let (_dir, ctx) = old_session_context();
        let f = filters(None, None);
        let run = |section: Option<&str>| {
            export(
                &ctx,
                "efficiency",
                "csv",
                &f,
                &ExportOptions {
                    section: section.map(Into::into),
                    ..ExportOptions::default()
                },
            )
        };
        let cache = run(None).unwrap().content;
        assert!(cache.starts_with("key,"), "{cache}");
        assert_eq!(run(Some("cache")).unwrap().content, cache);
        let roles = run(Some("roles")).unwrap().content;
        assert!(roles.starts_with("role,kind,runs,"), "{roles}");
        assert_eq!(run(Some("nope")).unwrap_err(), "unknown section `nope`");
    }

    #[test]
    fn cost_csv_export_takes_the_without_table_when_it_is_set() {
        let (_dir, ctx) = old_session_context();
        let f = filters(None, None);
        let run = |without: &[&str]| {
            export(
                &ctx,
                "cost",
                "csv",
                &f,
                &ExportOptions {
                    without: without.iter().map(|s| (*s).to_owned()).collect(),
                    what_if: Some("claude-haiku-4-5".into()),
                    ..ExportOptions::default()
                },
            )
        };
        let csv = run(&["skill:nope"]).unwrap().content;
        assert!(csv.starts_with("item,kind,installations,"), "{csv}");
        let plain = run(&[]).unwrap().content;
        assert!(plain.starts_with("model,requests,actual_usd,"), "{plain}");
        let err = run(&["nope"]).unwrap_err();
        assert!(err.contains("KIND:NAME"), "{err}");
    }

    #[test]
    fn the_default_unused_window_is_thirty_days_before_until() {
        let (_dir, ctx) = old_session_context();
        let f = filters(None, Some("2026-01-20"));
        let a = unused(&ctx, &f).unwrap();
        assert_eq!(a.data.sessions, 1);
        // Counted from now, the default window would end long after `until` and be empty.
        let f = filters(None, Some("2026-01-05"));
        assert_eq!(unused(&ctx, &f).unwrap().data.sessions, 0);
    }
    /// Yields a session with one request at each of the given instants and counts how often it is read.
    struct Counting {
        ends: Vec<&'static str>,
        reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl crate::adapter::Adapter for Counting {
        fn id(&self) -> Source {
            Source::ClaudeCode
        }

        fn detect(&self, _env: &Env) -> crate::adapter::Detection {
            crate::adapter::Detection::found(vec!["/dummy".into()])
        }

        fn sessions<'a>(
            &'a self,
            _env: &'a Env,
            _filter: &'a SessionFilter,
        ) -> crate::adapter::SessionIter<'a> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::new(self.ends.iter().map(|end| {
                let mut s = crate::model::Session::new(*end, Source::ClaudeCode);
                let end: Timestamp = end.parse().unwrap();
                s.ended_at = Some(end);
                let mut se = SessionEvents::new(s);
                let request = crate::model::Usage::default();
                se.push(Some(end), crate::model::EventKind::Usage(request));
                Ok(se)
            }))
        }
    }

    fn counting_context(
        ends: Vec<&'static str>,
    ) -> (Context, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = Registry::new();
        registry.register(Box::new(Counting {
            ends,
            reads: reads.clone(),
        }));
        let ctx = Context {
            env: Env::for_home("/h"),
            registry,
        };
        (ctx, reads)
    }

    fn ids(sessions: &[SessionEvents]) -> Vec<&str> {
        let mut ids: Vec<&str> = sessions.iter().map(|s| s.session.id.as_str()).collect();
        ids.sort();
        ids
    }

    #[test]
    fn windows_read_once_and_split_at_the_border() {
        // now is 2026-10-10T12:03:20Z, rounded to 12:00:00; the period is 2026-10-03..2026-10-10T12:00.
        let (ctx, reads) = counting_context(vec![
            "2026-09-26T00:00:00Z", // the week before
            "2026-10-02T23:59:59Z", // the week before, just
            "2026-10-03T00:00:00Z", // exactly the boundary: current
            "2026-10-09T00:00:00Z", // current
            "2026-10-10T12:00:00Z", // exactly until: neither
            "2026-09-01T00:00:00Z", // before both
        ]);
        let f = filters(Some("2026-10-03"), None);
        let (w, current, against, _, errors) = windows_at(&ctx, &f, None, now()).unwrap();
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(errors.is_empty());
        assert_eq!(
            ids(&current),
            ["2026-10-03T00:00:00Z", "2026-10-09T00:00:00Z"]
        );
        assert_eq!(
            ids(&against),
            ["2026-09-26T00:00:00Z", "2026-10-02T23:59:59Z"]
        );
        assert_eq!((w.current.sessions, w.against.sessions), (2, 2));
        assert!(!w.normalized);
    }

    #[test]
    fn the_default_comparison_window_is_the_one_of_the_same_length_before() {
        let (ctx, _) = counting_context(vec![]);
        let f = filters(Some("2026-10-03"), Some("2026-10-10"));
        let (w, _, _, _, _) = windows_at(&ctx, &f, None, now()).unwrap();
        assert_eq!(w.current.since.to_string(), "2026-10-03T00:00:00Z");
        assert_eq!(w.current.until.to_string(), "2026-10-10T00:00:00Z");
        assert_eq!(w.against.since.to_string(), "2026-09-26T00:00:00Z");
        assert_eq!(w.against.until.to_string(), "2026-10-03T00:00:00Z");
        assert!(!w.normalized);
        // Without a period: the last thirty days and the thirty before.
        let (w, _, _, _, _) = windows_at(&ctx, &filters(None, None), None, now()).unwrap();
        assert_eq!(w.current.since.to_string(), "2026-09-10T12:00:00Z");
        assert_eq!(w.against.since.to_string(), "2026-08-11T12:00:00Z");
        assert_eq!(w.against.until, w.current.since);
    }

    #[test]
    fn an_overlapping_against_is_an_error_and_reads_nothing() {
        let (ctx, reads) = counting_context(vec![]);
        let f = filters(Some("2026-10-03"), Some("2026-10-10"));
        let against = Some((
            "2026-10-01T00:00:00Z".parse().unwrap(),
            "2026-10-05T00:00:00Z".parse().unwrap(),
        ));
        let err = windows_at(&ctx, &f, against, now()).unwrap_err();
        assert!(err.contains("overlaps"), "{err}");
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn a_check_reads_once_and_builds_its_windows_from_the_date() {
        let (ctx, reads) = counting_context(vec![
            "2026-09-30T00:00:00Z", // before
            "2026-10-03T00:00:00Z", // exactly the date: after
            "2026-10-09T00:00:00Z", // after
            "2026-09-01T00:00:00Z", // before both
        ]);
        let f = filters(None, None);
        let a = tips_check_at(&ctx, &f, "2026-10-03", 5, now()).unwrap();
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
        let w = a.data.windows;
        assert_eq!(w.current.since.to_string(), "2026-10-03T00:00:00Z");
        assert_eq!(w.current.until.to_string(), "2026-10-10T12:00:00Z");
        assert_eq!(w.against.until, w.current.since);
        assert_eq!(w.against.since.to_string(), "2026-09-25T12:00:00Z");
        assert_eq!((w.current.sessions, w.against.sessions), (2, 1));
        assert!(a.errors.is_empty(), "{:?}", a.errors);
    }

    #[test]
    fn a_check_ends_at_the_given_until() {
        let (ctx, _) = counting_context(vec![]);
        let f = filters(None, Some("2026-10-05"));
        let a = tips_check_at(&ctx, &f, "2026-10-03", 5, now()).unwrap();
        let w = a.data.windows;
        assert_eq!(w.current.until.to_string(), "2026-10-05T00:00:00Z");
        assert_eq!(w.against.since.to_string(), "2026-10-01T00:00:00Z");
    }

    #[test]
    fn a_check_ignores_since_with_a_warning() {
        let (ctx, _) = counting_context(vec![]);
        let f = filters(Some("2026-01-01"), None);
        let a = tips_check_at(&ctx, &f, "2026-10-03", 5, now()).unwrap();
        assert_eq!(
            a.data.windows.current.since.to_string(),
            "2026-10-03T00:00:00Z"
        );
        assert!(
            a.errors.iter().any(|e| e.contains("since is ignored")),
            "{:?}",
            a.errors
        );
    }

    #[test]
    fn a_check_with_a_future_date_or_a_short_window_is_an_error() {
        let (ctx, reads) = counting_context(vec![]);
        let f = filters(None, None);
        let err = tips_check_at(&ctx, &f, "2026-10-11", 5, now()).unwrap_err();
        assert!(err.contains("in the future"), "{err}");
        let err = tips_check_at(&ctx, &f, "2026-10-10T00:00:00Z", 5, now()).unwrap_err();
        assert!(err.contains("shorter than 1 day"), "{err}");
        let err = tips_check_at(&ctx, &f, "soon", 5, now()).unwrap_err();
        assert!(err.starts_with("changed_at: cannot parse"), "{err}");
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}
