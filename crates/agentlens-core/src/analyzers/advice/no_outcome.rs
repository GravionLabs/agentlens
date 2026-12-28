//! Sessions without an outcome.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, session_label, share};
use crate::analyzers::advice::types::{Finding, FindingKind, Item};
use crate::analyzers::{cost, flow};
use crate::model::{EventKind, SessionEvents, Source};
use crate::tokens::Tokens;
use std::path::PathBuf;

/// A session is judged by NoOutcome from this many main-agent requests ...
pub const NO_OUTCOME_MIN_REQUESTS: u64 = 20;

/// ... and at least this many files written; it counts when it has no commit and no pull request.
pub const NO_OUTCOME_MIN_FILES_WRITTEN: u64 = 1;

/// The NoOutcome finding needs at least this many listed sessions ...
pub const MIN_NO_OUTCOME_SESSIONS: usize = 3;

/// ... whose tokens are at least this share of the period's tokens (0.05 is 5 %).
pub const MIN_NO_OUTCOME_SHARE: f64 = 0.05;

/// One session in the input of the NoOutcome finding.
#[derive(Debug, Clone, PartialEq)]
pub struct NoOutcomeSession {
    pub id: String,
    pub source: Source,
    pub project: Option<PathBuf>,
    /// Requests of the main agent in the whole session.
    pub main_requests: u64,
    /// Distinct files the session wrote ([`flow::files`]).
    pub files_written: u64,
    /// Input, output and cache tokens of its requests in the period, subagents included.
    pub tokens: u64,
    /// Whether every one of those requests was measured.
    pub measured: bool,
}

/// The input of the NoOutcome finding.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoOutcomeUse {
    /// Sessions with at least [`NO_OUTCOME_MIN_REQUESTS`] main-agent requests and
    /// [`NO_OUTCOME_MIN_FILES_WRITTEN`] file written, without a commit and a pull request; most
    /// tokens first.
    pub sessions: Vec<NoOutcomeSession>,
    /// The clients of the period that do not record commits, pull requests or files; their
    /// sessions are not judged. Ordered by client.
    pub unjudged: Vec<Source>,
}

/// The input of the NoOutcome finding. The sessions that end in the period are judged, each by all its
/// events and by itself: a later session that commits its work does not clear it.
pub fn no_outcome_use(sessions: &[SessionEvents], period: &Period) -> NoOutcomeUse {
    let mut out = NoOutcomeUse::default();
    for se in sessions.iter().filter(|se| period.ends_in(&se.session)) {
        let (Some(outcome), Some(files)) = (cost::session_outcome(se), flow::files(se)) else {
            if !out.unjudged.contains(&se.session.source) {
                out.unjudged.push(se.session.source);
            }
            continue;
        };
        if outcome.commits > 0 || outcome.pull_requests > 0 {
            continue;
        }
        let (mut main_requests, mut tokens, mut measured) = (0, 0, true);
        for e in &se.events {
            if let EventKind::Usage(u) = &e.kind {
                if !u.subagent {
                    main_requests += 1;
                }
                if period.counts(&se.session, e) {
                    tokens += u.total_input() + u.output;
                    measured &= u.measured;
                }
            }
        }
        if main_requests >= NO_OUTCOME_MIN_REQUESTS && files.written >= NO_OUTCOME_MIN_FILES_WRITTEN
        {
            out.sessions.push(NoOutcomeSession {
                id: se.session.id.clone(),
                source: se.session.source,
                project: se.session.project_dir.clone(),
                main_requests,
                files_written: files.written,
                tokens,
                measured,
            });
        }
    }
    out.unjudged.sort_by_key(|s| s.id());
    out.sessions.sort_by(|a, b| {
        b.tokens
            .cmp(&a.tokens)
            .then_with(|| a.source.id().cmp(b.source.id()))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Sessions that wrote files and ended without a commit or a pull request. No saving: weight 0.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>, no_outcome: &NoOutcomeUse) {
    let total_tokens = input.total_tokens;
    {
        let listed = &no_outcome.sessions;
        let tokens: u64 = listed.iter().map(|s| s.tokens).sum();
        let token_share = share(tokens, total_tokens.count);
        if listed.len() >= MIN_NO_OUTCOME_SESSIONS
            && token_share.is_some_and(|s| s >= MIN_NO_OUTCOME_SHARE)
        {
            let items: Vec<Item> = listed
                .iter()
                .take(TOP)
                .map(|s| Item {
                    name: session_label(s.project.as_deref(), &s.id),
                    tokens: Tokens {
                        count: s.tokens,
                        measured: s.measured,
                    },
                    requests: s.main_requests,
                    detail: format!(
                        "{} main-agent requests, {} {} written, {} tokens",
                        n(s.main_requests),
                        n(s.files_written),
                        if s.files_written == 1 {
                            "file"
                        } else {
                            "files"
                        },
                        n(s.tokens)
                    ),
                    referenced_by: Vec::new(),
                    session_id: Some(s.id.clone()),
                })
                .collect();
            let total = Tokens {
                count: tokens,
                measured: listed.iter().all(|s| s.measured),
            };
            let mut f = finding(FindingKind::NoOutcome, listed.len(), items, Some(total));
            f.share_of_total_tokens = token_share;
            f.notes.push(format!(
                "Listed are sessions with at least {} main-agent requests and at least {} written file that have no commit and no pull request. Shown from {} such sessions that together hold at least {:.0}% of the period's tokens. No saving is estimated.",
                n(NO_OUTCOME_MIN_REQUESTS),
                n(NO_OUTCOME_MIN_FILES_WRITTEN),
                MIN_NO_OUTCOME_SESSIONS,
                MIN_NO_OUTCOME_SHARE * 100.0
            ));
            f.notes.push(
                "The signal is a proxy. Commits and pull requests read from tool calls are a lower bound, a commit made by the user or by a later session is not seen, and a session that only explored is listed when it wrote a file. A session is judged by itself; later sessions are not looked at."
                    .to_owned(),
            );
            if !no_outcome.unjudged.is_empty() {
                let names: Vec<&str> = no_outcome.unjudged.iter().map(|s| s.id()).collect();
                f.notes.push(format!(
                    "Sessions of {} are not judged: the client records no commits, pull requests or written files.",
                    names.join(", ")
                ));
            }
            findings.push((f, 0.0));
        }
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
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::Req;
    use crate::analyzers::advice::test_support::{before_event, by_the_minute, from_event};

    use crate::analyzers::advice::test_support::{find, find_none, report, requests};
    use crate::analyzers::advice::types::{AdviceReport, Impact};
    use crate::model::DeliveredKind;
    use crate::references::References;

    /// A session of `source` with `main` main-agent requests of 1,000 tokens, one subagent request, a
    /// written file per entry of `written`, a read file, and the delivered results of `delivered`.
    fn outcome_session(
        id: &str,
        source: Source,
        main: usize,
        written: &[&str],
        delivered: &[DeliveredKind],
    ) -> SessionEvents {
        use crate::model::Event;
        let mut reqs: Vec<Req> = (0..main).map(|_| ("m", 1_000, 0, 0, false)).collect();
        reqs.push(("m", 1_000, 0, 0, true));
        let mut se = requests(id, &reqs);
        se.session.source = source;
        let event = |kind| Event {
            agent_id: None,
            at: None,
            kind,
        };
        for path in written {
            se.events.push(event(EventKind::FileTouched {
                path: (*path).to_owned(),
                write: true,
                measured: false,
            }));
        }
        se.events.push(event(EventKind::FileTouched {
            path: "/p/read.rs".to_owned(),
            write: false,
            measured: false,
        }));
        for kind in delivered {
            se.events.push(event(EventKind::Delivered {
                kind: *kind,
                measured: false,
            }));
        }
        se
    }

    /// A claude-code session that qualifies: 20 main-agent requests, one written file, no result.
    fn open_session(id: &str) -> SessionEvents {
        outcome_session(id, Source::ClaudeCode, 20, &["/p/a.rs"], &[])
    }

    /// The advice for `sessions` where the period holds `total` tokens.
    fn no_outcome_advice(sessions: &[SessionEvents], total: u64) -> AdviceReport {
        let mut r = report(vec![]);
        r.totals.tokens = total;
        analyze_with(
            &r,
            &References::new(),
            &[],
            &ContextSaving::default(),
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &no_outcome_use(sessions, &Period::default()),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::default(),
        )
    }

    #[test]
    fn sessions_without_a_commit_or_pull_request_are_a_no_outcome_finding_without_a_saving() {
        // Each session: 21 requests of 1,000 tokens = 21,000 tokens; three of them 63,000 of 1,000,000.
        let a = no_outcome_advice(
            &[
                open_session("a"),
                outcome_session("b", Source::ClaudeCode, 30, &["/p/a.rs", "/p/b.rs"], &[]),
                open_session("c"),
            ],
            1_000_000,
        );
        let f = find(&a, FindingKind::NoOutcome);
        assert_eq!(f.count, 3);
        assert_eq!(f.items.len(), 3);
        assert_eq!(f.impact, Impact::none());
        assert_eq!(f.explanation, FindingKind::NoOutcome.explanation());
        assert!(f.action.contains("commit, push and open a PR"));
        // The largest session first.
        assert_eq!(f.items[0].session_id.as_deref(), Some("b"));
        assert_eq!(
            f.items[0].detail,
            "30 main-agent requests, 2 files written, 31,000 tokens"
        );
        assert_eq!(f.items[0].tokens, Tokens::measured(31_000));
        assert_eq!(f.total, Some(Tokens::measured(73_000)));
        assert!((f.share_of_total_tokens.unwrap() - 0.073).abs() < 1e-9);
        assert!(f.notes.iter().any(|n| n.contains("lower bound")));
    }

    #[test]
    fn a_session_with_a_result_few_requests_or_no_written_file_is_not_listed() {
        let sessions = [
            open_session("listed"),
            outcome_session(
                "commit",
                Source::ClaudeCode,
                25,
                &["/p/a.rs"],
                &[DeliveredKind::Commit],
            ),
            outcome_session(
                "pr",
                Source::ClaudeCode,
                25,
                &["/p/a.rs"],
                &[DeliveredKind::PullRequest],
            ),
            outcome_session("short", Source::ClaudeCode, 19, &["/p/a.rs"], &[]),
            outcome_session("reader", Source::ClaudeCode, 25, &[], &[]),
        ];
        let ids: Vec<String> = no_outcome_use(&sessions, &Period::default())
            .sessions
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["listed"]);
    }

    #[test]
    fn subagent_requests_do_not_count_towards_the_minimum() {
        // 19 main-agent requests and one subagent request: not judged.
        let s = outcome_session("a", Source::ClaudeCode, 19, &["/p/a.rs"], &[]);
        assert!(no_outcome_use(&[s], &Period::default()).sessions.is_empty());
        let s = outcome_session("a", Source::ClaudeCode, 20, &["/p/a.rs"], &[]);
        assert_eq!(
            no_outcome_use(&[s], &Period::default()).sessions[0].main_requests,
            20
        );
    }

    #[test]
    fn two_sessions_are_no_finding() {
        let a = no_outcome_advice(&[open_session("a"), open_session("b")], 100_000);
        assert!(find_none(&a, FindingKind::NoOutcome));
    }

    #[test]
    fn the_share_gate_is_five_percent_of_the_period_tokens() {
        let sessions = [open_session("a"), open_session("b"), open_session("c")];
        // 63,000 tokens: 5 % of 1,260,000 exactly.
        let at = no_outcome_advice(&sessions, 1_260_000);
        assert!(!find_none(&at, FindingKind::NoOutcome), "exactly 5 % shows");
        let below = no_outcome_advice(&sessions, 1_260_001);
        assert!(find_none(&below, FindingKind::NoOutcome));
        let unknown = no_outcome_advice(&sessions, 0);
        assert!(
            find_none(&unknown, FindingKind::NoOutcome),
            "no period tokens"
        );
    }

    #[test]
    fn the_rows_are_the_top_ten_sessions_by_tokens_and_count_says_how_many() {
        let sessions: Vec<SessionEvents> = (0..12)
            .map(|i| {
                outcome_session(
                    &format!("s{i:02}"),
                    Source::ClaudeCode,
                    20 + i,
                    &["/p/a"],
                    &[],
                )
            })
            .collect();
        let a = no_outcome_advice(&sessions, 400_000);
        let f = find(&a, FindingKind::NoOutcome);
        assert_eq!(f.count, 12);
        assert_eq!(f.items.len(), TOP);
        assert_eq!(f.items[0].session_id.as_deref(), Some("s11"));
    }

    #[test]
    fn a_source_without_the_data_is_not_judged_and_the_note_names_it() {
        let sessions = [
            open_session("a"),
            open_session("b"),
            open_session("c"),
            outcome_session("v", Source::VsCodeCopilot, 50, &["/p/a.rs"], &[]),
            outcome_session("o", Source::Otel, 50, &["/p/a.rs"], &[]),
        ];
        let used = no_outcome_use(&sessions, &Period::default());
        assert_eq!(used.sessions.len(), 3);
        assert_eq!(used.unjudged, [Source::Otel, Source::VsCodeCopilot]);
        let a = no_outcome_advice(&sessions, 200_000);
        let f = find(&a, FindingKind::NoOutcome);
        assert_eq!(f.count, 3);
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("otel, vscode-copilot") && n.contains("not judged")),
            "{:?}",
            f.notes
        );
        let without = no_outcome_advice(&sessions[..3], 200_000);
        let f = find(&without, FindingKind::NoOutcome);
        assert!(f.notes.iter().all(|n| !n.contains("not judged")));
    }

    #[test]
    fn a_finding_without_a_saving_ranks_after_findings_with_one() {
        let a = no_outcome_advice(
            &[open_session("a"), open_session("b"), open_session("c")],
            100_000,
        );
        let f = find(&a, FindingKind::NoOutcome);
        assert_eq!(f.impact.saving.count, 0);
        assert_eq!(f.impact.saving_usd, None);
    }

    #[test]
    fn a_session_is_judged_whole_in_the_period_in_which_it_ends() {
        // 20 main-agent requests, one of a subagent, a written and a read file. The last three
        // requests, of 1,000 tokens each, lie in the period.
        let se = by_the_minute(open_session("s"));
        let of = |p: Period| no_outcome_use(&p.up_to_end(std::slice::from_ref(&se)), &p);
        let ended = of(from_event(18));
        let s = &ended.sessions[0];
        assert_eq!((s.main_requests, s.files_written, s.tokens), (20, 1, 3_000));
        assert_eq!(of(before_event(22)), NoOutcomeUse::default(), "it goes on");
    }
}
