//! Stuck sessions.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, session_label, share};
use crate::analyzers::advice::types::{Finding, FindingKind, Item};
use crate::analyzers::cost;
use crate::model::{EventKind, SessionEvents, Source, ToolStatus};
use crate::tokens::Tokens;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// StuckSession: a session needs at least this many main-agent requests ...
pub const STUCK_MIN_REQUESTS: u64 = 100;

/// ... and at least this many times the period's median of main-agent requests per session.
pub const STUCK_REQUEST_FACTOR: u64 = 3;

/// StuckSession: a tool error rate of at least this share of the calls with a known outcome (0.2 is
/// 20 %) ...
pub const STUCK_ERROR_RATE: f64 = 0.2;

/// ... with at least this many errors, is one of the two signs of a stuck session ...
pub const STUCK_MIN_ERRORS: u64 = 10;

/// ... the other is one file written at least this many times in the session.
pub const STUCK_REPEATED_WRITES: u64 = 5;

/// One session the StuckSession finding lists, with its evidence.
#[derive(Debug, Clone, PartialEq)]
pub struct StuckSession {
    pub id: String,
    pub source: Source,
    pub project: Option<PathBuf>,
    /// Main-agent requests of the whole session.
    pub requests: u64,
    /// Tool calls with a known outcome (`Ok` or `Error`) and the failed ones among them.
    pub known_calls: u64,
    pub errors: u64,
    /// The most writing tool calls on one path.
    pub max_writes: u64,
    /// All tokens of its requests in the period (input, output and cache), main agent and subagents.
    pub tokens: u64,
    /// `false` if one of those requests was estimated.
    pub measured: bool,
}

impl StuckSession {
    /// The failed share of the calls with a known outcome, `None` without such a call.
    pub fn error_rate(&self) -> Option<f64> {
        (self.known_calls > 0).then(|| self.errors as f64 / self.known_calls as f64)
    }
}

/// The input of the StuckSession finding.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StuckUse {
    /// The sessions that meet the rule, the most tokens first.
    pub sessions: Vec<StuckSession>,
    /// The median of main-agent requests per session that ends in the period, 0 without a request.
    pub median_requests: f64,
}

/// The median of the values, 0 for none.
fn median(mut values: Vec<u64>) -> f64 {
    values.sort_unstable();
    match values.len() {
        0 => 0.0,
        len if len % 2 == 1 => values[len / 2] as f64,
        len => (values[len / 2 - 1] + values[len / 2]) as f64 / 2.0,
    }
}

/// The input of the StuckSession finding: the sessions without a commit or a pull request that have at
/// least [`STUCK_MIN_REQUESTS`] main-agent requests and [`STUCK_REQUEST_FACTOR`] times the period's median,
/// and either [`STUCK_MIN_ERRORS`] errors at a rate of [`STUCK_ERROR_RATE`], or a file written
/// [`STUCK_REPEATED_WRITES`] times. A session of a client that records neither outcome nor files (VS Code
/// Copilot, OpenTelemetry) is not judged. Tool calls without an outcome count as neither error nor
/// success, as in [`flow::errors`](crate::analyzers::flow::errors); writes are counted per path from the tool calls, nothing of the file
/// is read. The sessions that end in the period are judged, each by all its events.
pub fn stuck_use(sessions: &[SessionEvents], period: &Period) -> StuckUse {
    let main_requests = |se: &SessionEvents| {
        se.events
            .iter()
            .filter(|e| matches!(&e.kind, EventKind::Usage(u) if !u.subagent))
            .count() as u64
    };
    let ending = || sessions.iter().filter(|se| period.ends_in(&se.session));
    let median_requests = median(ending().map(main_requests).filter(|&r| r > 0).collect());
    let mut out = StuckUse {
        sessions: Vec::new(),
        median_requests,
    };
    for se in ending() {
        let Some(outcome) = cost::session_outcome(se) else {
            continue;
        };
        if outcome.commits > 0 || outcome.pull_requests > 0 {
            continue;
        }
        let requests = main_requests(se);
        if requests < STUCK_MIN_REQUESTS
            || (requests as f64) < median_requests * STUCK_REQUEST_FACTOR as f64
        {
            continue;
        }
        let mut row = StuckSession {
            id: se.session.id.clone(),
            source: se.session.source,
            project: se.session.project_dir.clone(),
            requests,
            known_calls: 0,
            errors: 0,
            max_writes: 0,
            tokens: 0,
            measured: true,
        };
        let mut writes: BTreeMap<&str, u64> = BTreeMap::new();
        for e in &se.events {
            match &e.kind {
                EventKind::Usage(u) if period.counts(&se.session, e) => {
                    row.tokens += u.total_input() + u.output;
                    row.measured &= u.measured;
                }
                EventKind::ToolCall(c) => match c.status {
                    ToolStatus::Ok => row.known_calls += 1,
                    ToolStatus::Error => {
                        row.known_calls += 1;
                        row.errors += 1;
                    }
                    ToolStatus::Unknown => {}
                },
                // The client's own list has one event per file; the tool calls are the repeated writes.
                EventKind::FileTouched {
                    path,
                    write: true,
                    measured: false,
                } => *writes.entry(path).or_default() += 1,
                _ => {}
            }
        }
        row.max_writes = writes.values().copied().max().unwrap_or(0);
        let many_errors = row.errors >= STUCK_MIN_ERRORS
            && row.error_rate().is_some_and(|r| r >= STUCK_ERROR_RATE);
        if many_errors || row.max_writes >= STUCK_REPEATED_WRITES {
            out.sessions.push(row);
        }
    }
    out.sessions.sort_by(|a, b| {
        b.tokens
            .cmp(&a.tokens)
            .then_with(|| a.source.id().cmp(b.source.id()))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Sessions that ran long without progress. No saving: weight 0, Impact::none().
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>, stuck: &StuckUse) {
    let total_tokens = input.total_tokens;
    if !stuck.sessions.is_empty() {
        let items: Vec<Item> = stuck
            .sessions
            .iter()
            .take(TOP)
            .map(|s| {
                let errors = match s.error_rate() {
                    Some(rate) => format!(
                        "{:.0}% of {} tool calls failed ({} errors)",
                        rate * 100.0,
                        n(s.known_calls),
                        n(s.errors)
                    ),
                    None => "no tool call with a known outcome".to_owned(),
                };
                let writes = match s.max_writes {
                    0 | 1 => "no file written twice".to_owned(),
                    w => format!("one file written {w} times"),
                };
                Item {
                    name: session_label(s.project.as_deref(), &s.id),
                    tokens: Tokens {
                        count: s.tokens,
                        measured: s.measured,
                    },
                    requests: s.requests,
                    detail: format!(
                        "{} requests, {errors}, {writes}, no commits, no pull requests",
                        n(s.requests)
                    ),
                    referenced_by: Vec::new(),
                    session_id: Some(s.id.clone()),
                }
            })
            .collect();
        let total = Tokens {
            count: stuck.sessions.iter().map(|s| s.tokens).sum(),
            measured: stuck.sessions.iter().all(|s| s.measured),
        };
        let mut f = finding(
            FindingKind::StuckSession,
            stuck.sessions.len(),
            items,
            Some(total),
        );
        f.share_of_total_tokens = share(total.count, total_tokens.count);
        f.notes.push(
            "A proxy from the order and outcome of tool calls, not proof: prompts and responses are not read, and a long session without a commit can be exploration, a review or work whose result lives elsewhere.".to_owned(),
        );
        f.notes.push(format!(
            "Listed: sessions without a commit or a pull request with at least {} main-agent requests and {} times the period's median ({}), and either at least {} errors at a rate of {:.0}% of the tool calls with a known outcome, or one file written at least {} times. Calls without a recorded outcome count as neither. Writes are counted per file, not per region.",
            n(STUCK_MIN_REQUESTS),
            STUCK_REQUEST_FACTOR,
            n(stuck.median_requests.round() as u64),
            n(STUCK_MIN_ERRORS),
            STUCK_ERROR_RATE * 100.0,
            n(STUCK_REPEATED_WRITES)
        ));
        f.notes.push(
            "VS Code Copilot and OpenTelemetry sessions record neither commits nor files and are not judged.".to_owned(),
        );
        f.notes.push(
            "No saving is estimated: what a fresh, hypothesis-driven session would have cost cannot be counted. A listed session can also be in Retry loops or Context size, whose savings stay as they are; the token share is not additive with theirs.".to_owned(),
        );
        if !total.measured {
            f.notes
                .push("Some requests are estimated, not reported by the client.".to_owned());
        }
        findings.push((f, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze_with;
    use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
    use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::model_mix::ModelMixUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::test_support::{Req, close, find, find_none, report, requests};
    use crate::analyzers::advice::test_support::{before_event, by_the_minute, from_event};
    use crate::analyzers::advice::types::{AdviceReport, Impact};

    use crate::references::References;

    /// What a test session of the StuckSession finding did besides its requests.
    #[derive(Default, Clone)]
    struct Work {
        ok: usize,
        errors: usize,
        unknown: usize,
        /// Writing tool calls on one path: (path, count).
        writes: Vec<(&'static str, usize)>,
        commit: bool,
        pull_request: bool,
    }

    /// A session of `source` with `requests` main-agent requests of 1,000 input tokens, one subagent
    /// request, and the tool calls and writes of `work`.
    fn stuck_session(id: &str, source: Source, requests: usize, work: &Work) -> SessionEvents {
        use crate::model::{DeliveredKind, Event, ToolCall};
        let mut se = requests_of(id, requests);
        se.session.source = source;
        let mut push = |kind: EventKind| {
            se.events.push(Event {
                agent_id: None,
                at: None,
                kind,
            })
        };
        let call = |status| {
            EventKind::ToolCall(ToolCall {
                name: "Bash".into(),
                input_summary: None,
                status,
                duration_ms: None,
            })
        };
        for _ in 0..work.ok {
            push(call(ToolStatus::Ok));
        }
        for _ in 0..work.errors {
            push(call(ToolStatus::Error));
        }
        for _ in 0..work.unknown {
            push(call(ToolStatus::Unknown));
        }
        for &(path, count) in &work.writes {
            for _ in 0..count {
                push(EventKind::FileTouched {
                    path: path.into(),
                    write: true,
                    measured: false,
                });
            }
        }
        if work.commit {
            push(EventKind::Delivered {
                kind: DeliveredKind::Commit,
                measured: false,
            });
        }
        if work.pull_request {
            push(EventKind::Delivered {
                kind: DeliveredKind::PullRequest,
                measured: false,
            });
        }
        se
    }

    fn requests_of(id: &str, count: usize) -> SessionEvents {
        let mut reqs: Vec<Req> = (0..count)
            .map(|_| ("test-model", 1_000, 0, 0, false))
            .collect();
        reqs.push(("test-model", 5_000, 0, 0, true));
        requests(id, &reqs)
    }

    /// Four short sessions of 50 requests: the period's median is 50.
    fn usual() -> Vec<SessionEvents> {
        (0..4)
            .map(|i| {
                stuck_session(
                    &format!("usual-{i}"),
                    Source::ClaudeCode,
                    50,
                    &Work::default(),
                )
            })
            .collect()
    }

    fn with_usual(extra: SessionEvents) -> Vec<SessionEvents> {
        let mut all = usual();
        all.push(extra);
        all
    }

    fn stuck_ids(sessions: &[SessionEvents]) -> Vec<String> {
        stuck_use(sessions, &Period::default())
            .sessions
            .into_iter()
            .map(|s| s.id)
            .collect()
    }

    fn stuck_advice(sessions: &[SessionEvents]) -> AdviceReport {
        let mut r = report(vec![]);
        r.totals.tokens = 1_000_000;
        r.totals.measured = true;
        analyze_with(
            &r,
            &References::new(),
            &[],
            &ContextSaving::default(),
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &stuck_use(sessions, &Period::default()),
            &Pricing::default(),
        )
    }

    fn failing() -> Work {
        Work {
            ok: 60,
            errors: 40,
            ..Work::default()
        }
    }

    #[test]
    fn a_long_session_with_many_errors_and_no_outcome_is_listed_with_its_evidence() {
        let sessions = with_usual(stuck_session(
            "stuck",
            Source::ClaudeCode,
            200,
            &Work {
                writes: vec![("src/a.rs", 9), ("src/b.rs", 2)],
                ..failing()
            },
        ));
        let a = stuck_advice(&sessions);
        let f = find(&a, FindingKind::StuckSession);
        assert_eq!(f.count, 1);
        assert_eq!(f.items.len(), 1);
        let item = &f.items[0];
        assert_eq!(item.session_id.as_deref(), Some("stuck"));
        assert_eq!(item.requests, 200);
        assert_eq!(
            item.detail,
            "200 requests, 40% of 100 tool calls failed (40 errors), one file written 9 times, no commits, no pull requests"
        );
        // 200 × 1,000 main-agent input plus the 5,000 of the subagent request.
        assert_eq!(f.total, Some(Tokens::measured(205_000)));
        assert!(close(f.share_of_total_tokens, 0.205));
        assert!(f.explanation.contains("proxy"));
        assert!(!f.action.is_empty());
        assert!(f.notes.iter().any(|n| n.contains("not proof")));
        assert!(f.notes.iter().any(|n| n.contains("not additive")));
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("VS Code Copilot and OpenTelemetry"))
        );
    }

    #[test]
    fn the_finding_has_no_saving_and_ranks_after_findings_with_one() {
        let sessions = with_usual(stuck_session("stuck", Source::ClaudeCode, 200, &failing()));
        let a = stuck_advice(&sessions);
        let f = find(&a, FindingKind::StuckSession);
        assert_eq!(f.impact, Impact::none());
        assert_eq!(f.impact.saving_usd, None);
        assert_eq!(f.rank, 1, "alone, it is the first of the findings");
    }

    #[test]
    fn one_file_written_five_times_lists_a_session_and_four_times_does_not() {
        let writes = |count| Work {
            writes: vec![("src/a.rs", count)],
            ok: 20,
            ..Work::default()
        };
        let five = with_usual(stuck_session("five", Source::ClaudeCode, 200, &writes(5)));
        assert_eq!(stuck_ids(&five), ["five"]);
        let four = with_usual(stuck_session("four", Source::ClaudeCode, 200, &writes(4)));
        assert!(stuck_ids(&four).is_empty());
    }

    #[test]
    fn writes_are_counted_per_file_not_over_all_files() {
        let work = Work {
            writes: (0..5).map(|i| (["a", "b", "c", "d", "e"][i], 4)).collect(),
            ..Work::default()
        };
        let s = with_usual(stuck_session("spread", Source::ClaudeCode, 200, &work));
        assert!(stuck_ids(&s).is_empty());
    }

    #[test]
    fn a_file_list_of_the_client_is_no_repeated_write() {
        let mut se = stuck_session("own-list", Source::CopilotCli, 200, &Work::default());
        for _ in 0..6 {
            se.push(
                None,
                EventKind::FileTouched {
                    path: "src/a.rs".into(),
                    write: true,
                    measured: true,
                },
            );
        }
        assert!(stuck_ids(&with_usual(se)).is_empty());
    }

    #[test]
    fn a_commit_or_a_pull_request_clears_a_long_session() {
        for (commit, pull_request) in [(true, false), (false, true), (true, true)] {
            let work = Work {
                commit,
                pull_request,
                writes: vec![("src/a.rs", 9)],
                ..failing()
            };
            let s = with_usual(stuck_session("done", Source::ClaudeCode, 200, &work));
            assert!(stuck_ids(&s).is_empty(), "{commit} {pull_request}");
        }
    }

    #[test]
    fn errors_that_were_fixed_and_committed_are_not_listed() {
        let work = Work {
            ok: 20,
            errors: 80,
            commit: true,
            ..Work::default()
        };
        let s = with_usual(stuck_session("fixed", Source::ClaudeCode, 200, &work));
        assert!(stuck_ids(&s).is_empty());
    }

    #[test]
    fn a_short_session_with_a_high_error_rate_is_not_listed() {
        let work = Work {
            errors: 40,
            ok: 10,
            writes: vec![("src/a.rs", 9)],
            ..Work::default()
        };
        let s = with_usual(stuck_session("short", Source::ClaudeCode, 99, &work));
        assert!(stuck_ids(&s).is_empty());
        let s = with_usual(stuck_session("minimum", Source::ClaudeCode, 150, &work));
        assert_eq!(stuck_ids(&s), ["minimum"]);
    }

    #[test]
    fn a_session_must_be_three_times_the_median_of_the_period() {
        // The median of 50, 50, 50, 50 and 100 is 50: 100 requests are 2 × the median.
        let s = with_usual(stuck_session(
            "hundred",
            Source::ClaudeCode,
            100,
            &failing(),
        ));
        assert_eq!(stuck_use(&s, &Period::default()).median_requests, 50.0);
        assert!(stuck_ids(&s).is_empty());
        let s = with_usual(stuck_session(
            "one-fifty",
            Source::ClaudeCode,
            150,
            &failing(),
        ));
        assert_eq!(stuck_ids(&s), ["one-fifty"]);
        let s = with_usual(stuck_session(
            "one-forty-nine",
            Source::ClaudeCode,
            149,
            &failing(),
        ));
        assert!(stuck_ids(&s).is_empty());
    }

    #[test]
    fn the_error_rule_needs_ten_errors_and_a_fifth_of_the_calls() {
        let rule = |ok, errors| {
            let work = Work {
                ok,
                errors,
                ..Work::default()
            };
            !stuck_ids(&with_usual(stuck_session(
                "s",
                Source::ClaudeCode,
                200,
                &work,
            )))
            .is_empty()
        };
        assert!(rule(40, 10), "10 of 50 is 20 %");
        assert!(!rule(41, 10), "10 of 51 is below 20 %");
        assert!(!rule(0, 9), "9 errors are too few at any rate");
    }

    #[test]
    fn calls_without_an_outcome_are_neither_errors_nor_successes() {
        let work = Work {
            ok: 30,
            errors: 10,
            unknown: 100,
            ..Work::default()
        };
        // 10 of the 40 calls with an outcome failed (25 %); counted as successes, 10 of 140 would not.
        let s = with_usual(stuck_session("unknown", Source::ClaudeCode, 200, &work));
        let found = stuck_use(&s, &Period::default());
        assert_eq!(found.sessions.len(), 1);
        assert_eq!(found.sessions[0].known_calls, 40);
        assert!(close(found.sessions[0].error_rate(), 0.25));
    }

    #[test]
    fn clients_without_commits_and_files_are_not_judged() {
        for source in [Source::VsCodeCopilot, Source::Otel] {
            let s = with_usual(stuck_session("blind", source, 200, &failing()));
            assert!(stuck_ids(&s).is_empty(), "{source:?}");
        }
    }

    #[test]
    fn listed_sessions_are_cut_at_ten_most_tokens_first() {
        // Enough usual sessions to keep the median at 50.
        let mut sessions: Vec<SessionEvents> = (0..20).flat_map(|_| usual()).collect();
        for i in 0..12 {
            sessions.push(stuck_session(
                &format!("stuck-{i:02}"),
                Source::ClaudeCode,
                200 + i,
                &failing(),
            ));
        }
        let a = stuck_advice(&sessions);
        let f = find(&a, FindingKind::StuckSession);
        assert_eq!(f.count, 12);
        assert_eq!(f.items.len(), TOP);
        assert_eq!(f.items[0].session_id.as_deref(), Some("stuck-11"));
    }

    #[test]
    fn no_stuck_session_no_finding() {
        assert!(find_none(
            &stuck_advice(&usual()),
            FindingKind::StuckSession
        ));
    }

    #[test]
    fn a_session_that_does_not_end_in_the_period_is_not_judged_and_not_in_the_median() {
        let work = Work {
            errors: 10,
            ..Work::default()
        };
        // Events 0 to 119 are its main-agent requests, 120 the one of a subagent with 5,000 tokens.
        let long = by_the_minute(stuck_session("long", Source::ClaudeCode, 120, &work));
        let mut short = by_the_minute(requests_of("short", 10));
        let of = |sessions: &[SessionEvents], p: Period| stuck_use(&p.up_to_end(sessions), &p);
        let ended = of(std::slice::from_ref(&long), from_event(119));
        assert_eq!(ended.median_requests, 120.0, "all its requests");
        assert_eq!(ended.sessions, [], "not above 3 times the median");
        // The short session ends before the period and is no part of the median.
        assert_eq!(
            of(&[long.clone(), short.clone()], from_event(119)).median_requests,
            120.0
        );
        // It ends in the period: the median of 10 and 120 is 65, of 10, 10 and 120 it is 10.
        short.session.ended_at = long.session.ended_at;
        let judged = of(
            &[long.clone(), short.clone(), short.clone()],
            from_event(119),
        );
        assert_eq!(judged.median_requests, 10.0);
        let s = &judged.sessions[0];
        assert_eq!((s.requests, s.errors, s.tokens), (120, 10, 6_000));
        assert_eq!(
            of(&[long, short.clone(), short], before_event(125)).sessions,
            []
        );
    }
}
