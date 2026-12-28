//! The sessions that are active now, with their figures so far.
//!
//! A session is active when its last recorded event lies in the window before the given instant.
//! The figures are totals of the whole session, not of the window. Everything is decided from the
//! events, the prices and that instant: this module never asks the clock.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::adapter::Period;
use crate::analyzers::cost::{self, Grouping};
use crate::analyzers::flow;
use crate::model::{EventKind, Session, SessionEvents, Source};
use crate::prices::PriceTable;

/// The longest window: one day.
const MAX_MINUTES: u32 = 1_440;

/// For a source that records no end of a run, a run counts as running this long after its last
/// activity.
const RUN_ACTIVITY: SignedDuration = SignedDuration::from_mins(2);

/// The agent type the Claude Code adapter gives the run that stands for a whole workflow.
const WORKFLOW: &str = "workflow";

/// The active sessions at one instant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveReport {
    /// The instant the report is for.
    pub at: Timestamp,
    /// The start of the window: a listed session has an event at or after it.
    pub since: Timestamp,
    /// The most recently active first.
    pub sessions: Vec<LiveSession>,
}

/// One active session. The tokens and the cost are totals of the whole session with its subagents,
/// as in [`cost::SessionCost`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSession {
    pub source: Source,
    pub id: String,
    pub project: Option<PathBuf>,
    /// The worktree of `project` the session runs in, if it runs in one.
    pub worktree: Option<PathBuf>,
    pub branch: Option<String>,
    /// The model of the latest main-agent request.
    pub model: Option<String>,
    pub started_at: Option<Timestamp>,
    pub last_event_at: Timestamp,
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
    /// AI credits (GitHub Copilot CLI), measured; their own unit, never added to the USD values.
    pub ai_credits: f64,
    /// The total input of the latest main-agent request; `None` without one, and after a compaction
    /// until the next one.
    pub context_tokens: Option<u64>,
    /// The context window of `model`; `None` when it is unknown ([`flow::window_for`]).
    pub context_window: Option<u64>,
    /// `context_tokens` as a share of `context_window` (0 to 1); `None` when one of them is.
    pub context_share: Option<f64>,
    /// `None` for a source that records no runs.
    pub running_subagents: Option<RunningSubagents>,
}

impl LiveSession {
    /// At least one request has a price. Otherwise the cost is unknown, not zero.
    pub fn cost_known(&self) -> bool {
        self.requests > self.unpriced_requests
    }
}

/// The subagents of a session that run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningSubagents {
    pub count: u64,
    /// `true` when the client records the end of a run; `false` when a run counts as running because
    /// of its recent activity.
    pub measured: bool,
}

/// The start of the window of the last `minutes` minutes before `now`.
pub fn window_start(minutes: u32, now: Timestamp) -> Result<Timestamp, String> {
    if !(1..=MAX_MINUTES).contains(&minutes) {
        return Err(format!(
            "minutes must be from 1 to {MAX_MINUTES}, not {minutes}"
        ));
    }
    now.checked_sub(SignedDuration::from_mins(i64::from(minutes)))
        .map_err(|e| format!("the window starts out of range: {e}"))
}

/// The sessions with an event at or after `since`, as they are at `now`. An event later than `now` was
/// written while the files were read and counts too; a session without any time is left out.
pub fn analyze(
    sessions: &[SessionEvents],
    prices: &PriceTable,
    since: Timestamp,
    now: Timestamp,
) -> LiveReport {
    let mut live: Vec<LiveSession> = sessions
        .iter()
        .filter_map(|se| {
            let last = last_event(se).filter(|at| *at >= since)?;
            live_session(se, last, prices, now)
        })
        .collect();
    live.sort_by(|a, b| {
        (Reverse(a.last_event_at), a.source, &a.id).cmp(&(
            Reverse(b.last_event_at),
            b.source,
            &b.id,
        ))
    });
    LiveReport {
        at: now,
        since,
        sessions: live,
    }
}

/// The most recently active session with an event at or after `since` that `belongs` accepts, as it is
/// at `now`; of two with the same last event the first in the order of [`analyze`].
pub fn current(
    sessions: &[SessionEvents],
    prices: &PriceTable,
    since: Timestamp,
    now: Timestamp,
    belongs: impl Fn(&Session) -> bool,
) -> Option<LiveSession> {
    let mut candidates: Vec<(Timestamp, &SessionEvents)> = sessions
        .iter()
        .filter_map(|se| Some((last_event(se).filter(|at| *at >= since)?, se)))
        .filter(|(_, se)| belongs(&se.session))
        .collect();
    candidates.sort_by_key(|(last, se)| (Reverse(*last), se.session.source, &se.session.id));
    // Only the chosen session is priced.
    candidates
        .into_iter()
        .find_map(|(last, se)| live_session(se, last, prices, now))
}

/// `true` if the session ran in one of `directories`: in its worktree, or in its project when it has
/// none. `canonical` gives a directory of a session the form `directories` have.
pub fn ran_in(
    session: &Session,
    directories: &[PathBuf],
    canonical: impl Fn(&Path) -> PathBuf,
) -> bool {
    session
        .worktree_dir
        .as_deref()
        .or(session.project_dir.as_deref())
        .is_some_and(|dir| directories.contains(&canonical(dir)))
}

/// The latest time the session has. Its recorded end can be later than its last event, when the client
/// wrote a record that is no event.
fn last_event(se: &SessionEvents) -> Option<Timestamp> {
    se.events
        .iter()
        .filter_map(|e| e.at)
        .chain(se.session.ended_at)
        .chain(se.session.started_at)
        .max()
}

fn live_session(
    se: &SessionEvents,
    last_event_at: Timestamp,
    prices: &PriceTable,
    now: Timestamp,
) -> Option<LiveSession> {
    // The same computation as `cost --by session` without a period, so that the figures agree.
    let cost = cost::analyze_in(
        std::slice::from_ref(se),
        &Period::default(),
        prices,
        Grouping::Session,
        &TimeZone::UTC,
        now,
    )
    .sessions
    .pop()?;
    let context = context(se, prices);
    Some(LiveSession {
        source: se.session.source,
        id: se.session.id.clone(),
        project: se.session.project_dir.clone(),
        worktree: se.session.worktree_dir.clone(),
        branch: se.session.branch.clone(),
        model: context.model,
        started_at: se.session.started_at,
        last_event_at,
        requests: cost.requests,
        input: cost.input,
        output: cost.output,
        cache_read: cost.cache_read,
        cache_write: cost.cache_write,
        measured_usd: cost.measured_usd,
        estimated_usd: cost.estimated_usd,
        unpriced_requests: cost.unpriced_requests,
        ai_credits: cost.ai_credits,
        context_tokens: context.tokens,
        context_window: context.window,
        context_share: context
            .tokens
            .zip(context.window)
            .filter(|(_, window)| *window > 0)
            .map(|(tokens, window)| tokens as f64 / window as f64),
        running_subagents: running_subagents(se, now),
    })
}

struct Context {
    model: Option<String>,
    tokens: Option<u64>,
    window: Option<u64>,
}

/// What the main agent carries now, and the window of its model.
fn context(se: &SessionEvents, prices: &PriceTable) -> Context {
    let (mut model, mut tokens) = (None, None);
    for e in &se.events {
        match &e.kind {
            EventKind::Usage(u) if !u.subagent => {
                model = u.model.as_ref().or(se.session.model.as_ref());
                // OpenCode records a request that still runs with zero tokens: its size is not
                // known yet, so the one before it stands.
                if u.total_input() > 0 {
                    tokens = Some(u.total_input());
                }
            }
            EventKind::Compaction if e.agent_id.is_none() => tokens = None,
            _ => {}
        }
    }
    let largest = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Usage(u) if u.model.as_ref().or(se.session.model.as_ref()) == model => {
                Some(u.total_input())
            }
            _ => None,
        })
        // After a change of the model the context can come from a request on the one before.
        .chain(tokens)
        .max()
        .unwrap_or(0);
    Context {
        window: flow::window_for(prices, model.map(String::as_str), largest),
        model: model.cloned(),
        tokens,
    }
}

fn running_subagents(se: &SessionEvents, now: Timestamp) -> Option<RunningSubagents> {
    let runs = || {
        se.events.iter().filter_map(|e| match &e.kind {
            EventKind::AgentRun {
                agent_id,
                parent_agent_id,
                agent_type,
                started_at,
                ended_at,
                ..
            } => Some(Run {
                id: agent_id,
                parent: parent_agent_id.as_deref(),
                agent_type: agent_type.as_deref(),
                started_at: *started_at,
                ended_at: *ended_at,
            }),
            _ => None,
        })
    };
    let (count, measured) = match se.session.source {
        Source::CopilotCli => (runs().filter(|r| r.ended_at.is_none()).count(), true),
        Source::ClaudeCode | Source::OpenCode => {
            // `ended_at` is the last activity here, not an end.
            let active =
                |r: &Run| now.duration_since(r.ended_at.unwrap_or(r.started_at)) <= RUN_ACTIVITY;
            let whole_workflow = |r: &Run| {
                se.session.source == Source::ClaudeCode
                    && r.agent_type == Some(WORKFLOW)
                    && runs().any(|sub| sub.parent == Some(r.id))
            };
            let running = runs().filter(|r| active(r) && !whole_workflow(r)).count();
            (running, false)
        }
        Source::VsCodeCopilot | Source::Otel => return None,
    };
    Some(RunningSubagents {
        count: count as u64,
        measured,
    })
}

/// The part of an [`EventKind::AgentRun`] that says whether it runs.
struct Run<'a> {
    id: &'a str,
    parent: Option<&'a str>,
    agent_type: Option<&'a str>,
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Usage;

    const NOW: &str = "2026-10-01T12:00:00Z";

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// The instant `seconds` before [`NOW`].
    fn ago(seconds: i64) -> Timestamp {
        ts(NOW) - SignedDuration::from_secs(seconds)
    }

    fn prices() -> PriceTable {
        PriceTable::parse(
            r#"{"big": {"input": 1, "output": 2, "context_window": 1000},
                "small": {"input": 1, "output": 2, "context_window": 200}}"#,
        )
        .unwrap()
    }

    fn session(id: &str, source: Source, ended: Timestamp) -> SessionEvents {
        let mut s = Session::new(id, source);
        s.started_at = Some(ago(7_200));
        s.ended_at = Some(ended);
        SessionEvents::new(s)
    }

    fn usage(model: &str, input: u64, subagent: bool) -> EventKind {
        EventKind::Usage(Usage {
            model: Some(model.into()),
            input,
            subagent,
            ..Usage::default()
        })
    }

    fn run(
        id: &str,
        parent: Option<&str>,
        kind: Option<&str>,
        end: Option<Timestamp>,
    ) -> EventKind {
        EventKind::AgentRun {
            agent_id: id.into(),
            parent_agent_id: parent.map(str::to_owned),
            tool_use_id: None,
            agent_type: kind.map(str::to_owned),
            name: None,
            description: None,
            model: None,
            depth: Some(1),
            started_at: ago(600),
            ended_at: end,
        }
    }

    fn report(sessions: &[SessionEvents]) -> LiveReport {
        analyze(sessions, &prices(), ago(600), ts(NOW))
    }

    /// The one listed session of `source` with `events`.
    fn one(source: Source, events: Vec<EventKind>) -> LiveSession {
        let mut se = session("s", source, ago(10));
        for kind in events {
            se.push(Some(ago(60)), kind);
        }
        report(&[se]).sessions.remove(0)
    }

    fn context_of(events: Vec<EventKind>) -> (Option<u64>, Option<u64>, Option<f64>) {
        let s = one(Source::ClaudeCode, events);
        (s.context_tokens, s.context_window, s.context_share)
    }

    #[test]
    fn minutes_outside_one_day_are_an_error() {
        assert_eq!(window_start(1, ts(NOW)), Ok(ts("2026-10-01T11:59:00Z")));
        assert_eq!(window_start(1_440, ts(NOW)), Ok(ts("2026-09-30T12:00:00Z")));
        for minutes in [0, 1_441] {
            assert_eq!(
                window_start(minutes, ts(NOW)),
                Err(format!("minutes must be from 1 to 1440, not {minutes}"))
            );
        }
        assert!(window_start(1, Timestamp::MIN).is_err());
    }

    #[test]
    fn sessions_of_the_window_are_listed_with_the_most_recent_first() {
        // The last event decides, also when it is later than the recorded end or than `now`.
        let mut late = session("late", Source::ClaudeCode, ago(5_000));
        late.push(Some(ago(5)), EventKind::UserTurn);
        let timeless = SessionEvents::new(Session::new("timeless", Source::ClaudeCode));
        let r = report(&[
            session("start", Source::ClaudeCode, ago(600)),
            session("too-old", Source::ClaudeCode, ago(601)),
            session("tie-b", Source::ClaudeCode, ago(60)),
            session("tie-a", Source::ClaudeCode, ago(60)),
            timeless,
            late,
            session("after-now", Source::ClaudeCode, ago(-1)),
        ]);
        let ids: Vec<&str> = r.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["after-now", "late", "tie-a", "tie-b", "start"]);
        assert_eq!(r.sessions[1].last_event_at, ago(5));
        assert_eq!((r.at, r.since), (ts(NOW), ago(600)));
        assert_eq!(report(&[]).sessions, []);
    }

    #[test]
    fn figures_are_totals_of_the_whole_session_with_its_subagents() {
        let mut se = session("s", Source::ClaudeCode, ago(10));
        se.session.project_dir = Some("/work/demo".into());
        se.session.worktree_dir = Some("/work/demo/.worktrees/a".into());
        se.session.branch = Some("feat/a".into());
        let full = |model: &str, cost_usd, subagent| {
            EventKind::Usage(Usage {
                model: Some(model.into()),
                input: 100,
                output: 10,
                cache_read: 20,
                cache_write: 30,
                cost_usd,
                subagent,
                ai_credits: Some(0.5),
                ..Usage::default()
            })
        };
        // Long before the window, and still part of the totals.
        se.push(Some(ago(7_000)), full("big", Some(3.0), false));
        se.push(Some(ago(20)), full("small", None, false));
        se.push(Some(ago(15)), full("no-price", None, true));
        let s = report(&[se]).sessions.remove(0);
        assert_eq!(s.project, Some("/work/demo".into()));
        assert_eq!(s.worktree, Some("/work/demo/.worktrees/a".into()));
        assert_eq!(s.branch.as_deref(), Some("feat/a"));
        assert_eq!(s.model.as_deref(), Some("small"));
        assert_eq!(s.started_at, Some(ago(7_200)));
        assert_eq!((s.requests, s.unpriced_requests), (3, 1));
        assert_eq!(
            (s.input, s.output, s.cache_read, s.cache_write),
            (300, 30, 60, 90)
        );
        assert_eq!((s.measured_usd, s.ai_credits), (3.0, 1.5));
        assert!(s.estimated_usd > 0.0);
        assert!(s.cost_known());
    }

    #[test]
    fn a_session_without_a_request_has_an_unknown_cost() {
        let s = one(Source::ClaudeCode, vec![EventKind::UserTurn]);
        assert_eq!((s.requests, s.unpriced_requests), (0, 0));
        assert!(!s.cost_known());
        assert_eq!(s.model, None);
        assert_eq!(
            (s.context_tokens, s.context_window, s.context_share),
            (None, None, None)
        );
        // Only requests without a price: unknown as well.
        let s = one(Source::ClaudeCode, vec![usage("no-price", 5, false)]);
        assert_eq!((s.requests, s.unpriced_requests), (1, 1));
        assert!(!s.cost_known());
    }

    #[test]
    fn the_context_is_that_of_the_latest_main_agent_request() {
        assert_eq!(
            context_of(vec![
                usage("big", 400, false),
                usage("big", 250, false),
                usage("big", 900, true),
            ]),
            (Some(250), Some(1000), Some(0.25))
        );
        // Only a subagent has made a request.
        assert_eq!(
            context_of(vec![usage("big", 900, true)]),
            (None, None, None)
        );
    }

    #[test]
    fn a_compaction_empties_the_context_until_the_next_main_agent_request() {
        let mut events = vec![
            usage("big", 400, false),
            EventKind::Compaction,
            usage("big", 300, true),
        ];
        assert_eq!(context_of(events.clone()), (None, Some(1000), None));
        events.push(usage("big", 100, false));
        assert_eq!(context_of(events), (Some(100), Some(1000), Some(0.1)));
    }

    #[test]
    fn a_compaction_of_a_subagent_keeps_the_context() {
        let mut se = session("s", Source::CopilotCli, ago(10));
        se.push(Some(ago(60)), usage("big", 400, false));
        se.push_in(Some(ago(50)), EventKind::Compaction, Some("run".into()));
        assert_eq!(report(&[se]).sessions[0].context_tokens, Some(400));
    }

    #[test]
    fn a_request_that_still_runs_keeps_the_context_before_it() {
        assert_eq!(
            context_of(vec![usage("big", 400, false), usage("big", 0, false)]),
            (Some(400), Some(1000), Some(0.4))
        );
    }

    #[test]
    fn the_window_is_unknown_when_a_request_on_the_model_was_larger() {
        // Earlier, on another model: does not matter.
        assert_eq!(
            context_of(vec![usage("big", 900, false), usage("small", 100, false)]),
            (Some(100), Some(200), Some(0.5))
        );
        for subagent in [false, true] {
            assert_eq!(
                context_of(vec![
                    usage("small", 201, subagent),
                    usage("small", 100, false)
                ]),
                (Some(100), None, None)
            );
        }
        assert_eq!(
            context_of(vec![usage("no-price", 100, false)]),
            (Some(100), None, None)
        );
    }

    #[test]
    fn copilot_cli_counts_the_runs_without_a_recorded_end() {
        let s = one(
            Source::CopilotCli,
            vec![
                run("ended", None, None, Some(ago(1))),
                run("open", None, None, None),
                // Only Claude Code has a run that stands for a workflow.
                run("w", None, Some(WORKFLOW), None),
                run("sub", Some("w"), None, None),
            ],
        );
        let expected = RunningSubagents {
            count: 3,
            measured: true,
        };
        assert_eq!(s.running_subagents, Some(expected));
    }

    #[test]
    fn claude_code_and_opencode_count_the_runs_active_in_the_last_two_minutes() {
        for source in [Source::ClaudeCode, Source::OpenCode] {
            let s = one(
                source,
                vec![
                    run("active", None, None, Some(ago(120))),
                    run("idle", None, None, Some(ago(121))),
                    // No activity known but its start, ten minutes ago.
                    run("started", None, None, None),
                ],
            );
            let expected = RunningSubagents {
                count: 1,
                measured: false,
            };
            assert_eq!(s.running_subagents, Some(expected), "{source:?}");
        }
    }

    #[test]
    fn the_run_of_a_workflow_is_not_counted_next_to_its_subagents() {
        let s = one(
            Source::ClaudeCode,
            vec![
                run("w1", Some("wf"), Some("workflow-subagent"), Some(ago(5))),
                run("w2", Some("wf"), Some("workflow-subagent"), Some(ago(500))),
                run("wf", None, Some(WORKFLOW), Some(ago(5))),
            ],
        );
        assert_eq!(s.running_subagents.unwrap().count, 1);
    }

    #[test]
    fn a_source_without_run_data_has_no_count() {
        for source in [Source::VsCodeCopilot, Source::Otel] {
            assert_eq!(one(source, vec![]).running_subagents, None);
        }
        let none = one(Source::ClaudeCode, vec![]).running_subagents.unwrap();
        assert_eq!(none.count, 0);
    }

    #[test]
    fn the_current_session_is_the_most_recent_one_that_belongs() {
        let sessions = [
            session("older", Source::ClaudeCode, ago(300)),
            session("newest-elsewhere", Source::ClaudeCode, ago(1)),
            session("tie-b", Source::ClaudeCode, ago(60)),
            session("tie-a", Source::ClaudeCode, ago(60)),
        ];
        let pick = |since, belongs: fn(&Session) -> bool| {
            current(&sessions, &prices(), since, ts(NOW), belongs).map(|s| s.id)
        };
        let here = |s: &Session| s.id != "newest-elsewhere";
        assert_eq!(pick(ago(600), here).as_deref(), Some("tie-a"));
        assert_eq!(pick(ago(59), here), None);
        assert_eq!(pick(ago(600), |_| false), None);
    }

    #[test]
    fn a_session_ran_in_its_worktree_or_else_in_its_project() {
        let directories = [PathBuf::from("/work/demo/src"), "/work/demo".into()];
        let ran = |project: Option<&str>, worktree: Option<&str>| {
            let mut s = Session::new("s", Source::ClaudeCode);
            s.project_dir = project.map(Into::into);
            s.worktree_dir = worktree.map(Into::into);
            // `/link` stands for a symbolic link to `/work`.
            ran_in(&s, &directories, |dir| match dir.strip_prefix("/link") {
                Ok(rest) => Path::new("/work").join(rest),
                Err(_) => dir.to_path_buf(),
            })
        };
        assert!(ran(Some("/work/demo"), None));
        assert!(ran(Some("/link/demo/src"), None));
        // Below the directory, above the root, and without any directory.
        assert!(!ran(Some("/work/demo/src/deeper"), None));
        assert!(!ran(Some("/work"), None));
        assert!(!ran(None, None));
        // A linked worktree: the project is the main repository, the session did not run there.
        assert!(!ran(Some("/work/demo"), Some("/work/wt")));
        assert!(ran(Some("/work/other"), Some("/work/demo")));
    }
}
