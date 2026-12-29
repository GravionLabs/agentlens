use super::*;
use crate::analyzers::advice::analyze_with;
use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
use crate::analyzers::advice::context_size::context_saving;
use crate::analyzers::advice::delegation::DelegationUse;
use crate::analyzers::advice::model_mix::ModelMixUse;
use crate::analyzers::advice::no_outcome::NoOutcomeUse;
use crate::analyzers::advice::pricing::Pricing;
use crate::analyzers::advice::retry_loops::RetryLoopUse;
use crate::analyzers::advice::stuck_session::StuckUse;
use crate::analyzers::advice::test_support::{close, find, find_none, report};
use crate::analyzers::advice::types::AdviceReport;
use crate::model::Usage;
use crate::references::References;

/// One event of a session built for the context hygiene tests.
enum Hy {
    /// A main-agent request of this many tokens, all cache read.
    Req(u64),
    /// A subagent request of this many tokens.
    Sub(u64),
    Compact,
}

/// $2 input, $10 output, $2.50 cache write, $0.10 cache read for every `claude-h…` model, whose
/// documented window is 200,000 tokens.
fn hygiene_prices() -> PriceTable {
    PriceTable::parse(
        r#"{"claude-h": {"input": 2.0, "output": 10.0, "cache_write": 2.5, "cache_read": 0.1,
            "context_window": 200000}}"#,
    )
    .unwrap()
}

fn hy(id: &str, source: Source, model: &str, events: &[Hy]) -> SessionEvents {
    use crate::model::{Event, Session};
    SessionEvents {
        session: Session::new(id, source),
        events: events
            .iter()
            .map(|e| Event {
                agent_id: None,
                at: None,
                kind: match *e {
                    Hy::Req(tokens) | Hy::Sub(tokens) => EventKind::Usage(Usage {
                        model: Some(model.into()),
                        cache_read: tokens,
                        subagent: matches!(e, Hy::Sub(_)),
                        measured: true,
                        ..Usage::default()
                    }),
                    Hy::Compact => EventKind::Compaction,
                },
            })
            .collect(),
        warnings: Vec::new(),
    }
}

/// A session with two compactions: 10,000, 50,000, C, 20,000, 60,000, C, 30,000. The saving is
/// 40,000 + 10,000 + 50,000 + 20,000 = 120,000 tokens of cache read.
fn compacted(id: &str) -> SessionEvents {
    use Hy::*;
    hy(
        id,
        Source::ClaudeCode,
        "claude-h1",
        &[
            Req(10_000),
            Req(50_000),
            Compact,
            Req(20_000),
            Req(60_000),
            Compact,
            Req(30_000),
        ],
    )
}

fn hygiene_advice(sessions: &[SessionEvents]) -> AdviceReport {
    let table = hygiene_prices();
    let mut r = report(vec![]);
    r.totals.tokens = 1_000_000;
    analyze_with(
        &r,
        &References::new(),
        &[],
        &context_saving(sessions, &Period::default(), &table),
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &hygiene_saving(sessions, &Period::default(), &table),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::from_sessions(sessions, &Period::default(), &table),
    )
}

fn flagged(sessions: &[SessionEvents]) -> Vec<String> {
    hygiene_saving(sessions, &Period::default(), &hygiene_prices())
        .sessions
        .into_iter()
        .map(|h| h.session)
        .collect()
}

fn at(time: &str) -> Option<jiff::Timestamp> {
    Some(format!("2026-10-03T{time}Z").parse().unwrap())
}

#[test]
fn two_compactions_flag_a_session_and_one_does_not() {
    use Hy::*;
    let once = hy(
        "once",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(10_000), Req(90_000), Compact, Req(20_000)],
    );
    assert_eq!(flagged(&[compacted("twice"), once]), ["twice"]);
    let h = hygiene_saving(&[compacted("twice")], &Period::default(), &hygiene_prices());
    let s = &h.sessions[0];
    assert_eq!(
        (s.requests, s.first_tokens, s.peak_tokens, s.compactions),
        (5, 10_000, 60_000, 2)
    );
    assert_eq!(s.before_compaction, Some(55_000), "(50,000 + 60,000) / 2");
    assert!(!s.near_limit);
    assert_eq!((s.saved, s.measured), (120_000, true));
    assert_eq!(h.saving.cache_read, 120_000);
    assert_eq!(h.saving.requests, 5, "every main-agent request");
    // 120,000 × $0.10 per M.
    assert!(close(Some(h.saving.usd), 0.012), "{}", h.saving.usd);
}

#[test]
fn near_the_limit_without_a_compaction_is_flagged_and_with_one_it_is_not() {
    use Hy::*;
    let near = hy(
        "near",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(20_000), Req(120_000), Req(185_000), Sub(150_000)],
    );
    let near_compacted = hy(
        "near-compacted",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(20_000), Req(185_000), Compact, Req(30_000)],
    );
    let far = hy(
        "far",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(20_000), Req(100_000)],
    );
    let h = hygiene_saving(
        &[near, near_compacted, far],
        &Period::default(),
        &hygiene_prices(),
    );
    let ids: Vec<&str> = h.sessions.iter().map(|s| s.session.as_str()).collect();
    assert_eq!(ids, ["near"]);
    let s = &h.sessions[0];
    assert!(s.near_limit);
    assert_eq!((s.compactions, s.before_compaction), (0, None));
    assert_eq!(s.window, Some(200_000));
    // 100,000 + 165,000; the subagent's request is not the main context.
    assert_eq!(s.saved, 265_000);
    assert_eq!(s.requests, 3);
}

#[test]
fn the_finding_lists_the_flagged_sessions_with_their_evidence() {
    use Hy::*;
    let mut cleared = compacted("cleared");
    cleared.events.insert(
        0,
        crate::model::Event {
            agent_id: None,
            at: None,
            kind: EventKind::Clear,
        },
    );
    cleared.session.project_dir = Some("/work/demo".into());
    let near = hy(
        "near",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(20_000), Req(185_000)],
    );
    let a = hygiene_advice(&[cleared, compacted("plain"), near]);
    let f = find(&a, FindingKind::ContextHygiene);
    assert_eq!(f.count, 3);
    let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "(no project) · near",
            "demo · cleared",
            "(no project) · plain"
        ],
        "largest saving first, then by id"
    );
    assert_eq!(
        f.items[0].detail,
        "2 requests, peak 185,000 tokens, 0 compactions, 0 clears, near the limit; 20,000 tokens at the start"
    );
    assert_eq!(
        f.items[1].detail,
        "5 requests, peak 60,000 tokens, 2 compactions, 1 clear, not near the limit; 55,000 tokens before a compaction against 10,000 at the start"
    );
    assert_eq!(f.items[1].session_id.as_deref(), Some("cleared"));
    assert_eq!(f.items[1].tokens, Tokens::measured(120_000));
    assert_eq!(f.total, Some(Tokens::measured(165_000 + 240_000)));
    assert_eq!(f.share_of_total_tokens, Some(0.405));
    assert_eq!(f.impact.saving, Tokens::estimated(405_000));
    assert_eq!(f.impact.confidence, Confidence::Inferred);
    // 405,000 × $0.10 per M.
    assert!(close(f.impact.saving_usd, 0.0405), "{:?}", f.impact);
    assert!(
        f.notes
            .iter()
            .any(|n| n.contains("1 after a recorded /clear (Claude Code), ~0 by the proxy")),
        "{:?}",
        f.notes
    );
    assert!(f.notes.iter().any(|n| n.contains("% of the period's cost")));
    assert!(f.action.contains("/clear"));
}

/// An OpenCode session in `/work/demo` on `branch`, from `start` to `end`, with two compactions.
fn proxied(id: &str, branch: &str, start: &str, end: &str) -> SessionEvents {
    let mut se = compacted(id);
    se.session.source = Source::OpenCode;
    se.session.project_dir = Some("/work/demo".into());
    se.session.branch = Some(branch.into());
    se.session.started_at = at(start);
    se.session.ended_at = at(end);
    se
}

fn clears_of(sessions: &[SessionEvents]) -> Vec<(String, u64, bool)> {
    hygiene_saving(sessions, &Period::default(), &hygiene_prices())
        .sessions
        .into_iter()
        .map(|h| (h.session, h.clears, h.clears_measured))
        .collect::<Vec<_>>()
}

#[test]
fn the_proxy_counts_a_session_that_starts_right_after_another_on_the_same_branch() {
    let clears = clears_of(&[
        proxied("first", "feat/a", "10:00:00", "10:20:00"),
        // 30 seconds after `first` ended, same branch: a fresh start, estimated.
        proxied("same-branch", "feat/a", "10:20:30", "10:40:00"),
        // A queue: right after, but on another branch.
        proxied("other-branch", "feat/b", "10:40:10", "11:00:00"),
        // 61 seconds after `other-branch` ended, on its branch.
        proxied("too-late", "feat/b", "11:01:01", "11:20:00"),
    ]);
    let get = |id: &str| {
        clears
            .iter()
            .find(|c| c.0 == id)
            .map(|c| (c.1, c.2))
            .unwrap()
    };
    assert_eq!(get("same-branch"), (1, false));
    assert_eq!(get("other-branch"), (0, false));
    assert_eq!(get("too-late"), (0, false));
    assert_eq!(get("first"), (0, false));
    let h = hygiene_saving(
        &[
            proxied("first", "feat/a", "10:00:00", "10:20:00"),
            proxied("same-branch", "feat/a", "10:20:30", "10:40:00"),
        ],
        &Period::default(),
        &hygiene_prices(),
    );
    assert_eq!((h.fresh_measured, h.fresh_estimated), (0, 1));
}

#[test]
fn the_proxy_is_not_applied_where_the_client_records_a_clear() {
    let mut first = proxied("first", "feat/a", "10:00:00", "10:20:00");
    let mut next = proxied("next", "feat/a", "10:20:30", "10:40:00");
    first.session.source = Source::ClaudeCode;
    next.session.source = Source::ClaudeCode;
    assert_eq!(
        clears_of(&[first.clone(), next.clone()])
            .iter()
            .map(|c| (c.1, c.2))
            .collect::<Vec<_>>(),
        [(0, true), (0, true)],
        "no recorded clear, no proxy"
    );
    next.events.insert(
        0,
        crate::model::Event {
            agent_id: None,
            at: at("10:20:30"),
            kind: EventKind::Clear,
        },
    );
    let h = hygiene_saving(&[first, next], &Period::default(), &hygiene_prices());
    let next = h.sessions.iter().find(|s| s.session == "next").unwrap();
    assert_eq!((next.clears, next.clears_measured), (1, true));
    assert_eq!((h.fresh_measured, h.fresh_estimated), (1, 0));
}

#[test]
fn an_estimated_clear_carries_a_tilde() {
    let a = hygiene_advice(&[
        proxied("a", "feat/a", "10:00:00", "10:20:00"),
        proxied("b", "feat/a", "10:20:30", "10:40:00"),
        proxied("c", "feat/c", "12:00:00", "12:20:00"),
    ]);
    let f = find(&a, FindingKind::ContextHygiene);
    let b = f.items.iter().find(|i| i.name == "demo · b").unwrap();
    assert!(
        b.detail.contains("2 compactions, ~1 clear,"),
        "{}",
        b.detail
    );
    assert!(
        f.notes
            .iter()
            .any(|n| n.contains("0 after a recorded /clear (Claude Code), ~1 by the proxy")),
        "{:?}",
        f.notes
    );
}

#[test]
fn fewer_than_three_flagged_sessions_are_no_finding() {
    let a = hygiene_advice(&[compacted("a"), compacted("b")]);
    assert!(find_none(&a, FindingKind::ContextHygiene));
    let a = hygiene_advice(&[compacted("a"), compacted("b"), compacted("c")]);
    assert!(!find_none(&a, FindingKind::ContextHygiene));
}

#[test]
fn a_saving_below_five_percent_of_the_period_cost_is_no_finding() {
    // Three flagged sessions save 360,000 cache read tokens, $0.036; a request of 10M input costs $20.
    // Another model, so that the compactions of the others give it no observed window.
    let mut big = hy("big", Source::ClaudeCode, "claude-h2", &[]);
    big.events.push(crate::model::Event {
        agent_id: None,
        at: None,
        kind: EventKind::Usage(Usage {
            model: Some("claude-h2".into()),
            input: 10_000_000,
            measured: true,
            ..Usage::default()
        }),
    });
    let sessions = [compacted("a"), compacted("b"), compacted("c"), big];
    let h = hygiene_saving(&sessions, &Period::default(), &hygiene_prices());
    assert_eq!(h.sessions.len(), 3);
    assert!(h.period_usd > 20.0);
    assert!(find_none(
        &hygiene_advice(&sessions),
        FindingKind::ContextHygiene
    ));
    // Without any price the share is taken of the period's tokens: 360,000 of 1,000,000.
    let unpriced: Vec<SessionEvents> = ["a", "b", "c"]
        .iter()
        .map(|id| {
            let mut se = compacted(id);
            for e in &mut se.events {
                if let EventKind::Usage(u) = &mut e.kind {
                    u.model = Some("mystery".into());
                }
            }
            se
        })
        .collect();
    let a = hygiene_advice(&unpriced);
    let f = find(&a, FindingKind::ContextHygiene);
    assert_eq!(f.impact.saving_usd, None);
    assert!(
        f.notes
            .iter()
            .any(|n| n.contains("36.0% of the period's tokens (no price known)"))
    );
    assert!(f.notes.iter().any(|n| n.contains("not in the USD")));
    let mut r = report(vec![]);
    r.totals.tokens = 100_000_000;
    let table = hygiene_prices();
    let a = analyze_with(
        &r,
        &References::new(),
        &[],
        &ContextSaving::default(),
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &hygiene_saving(&unpriced, &Period::default(), &table),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::from_sessions(&unpriced, &Period::default(), &table),
    );
    assert!(
        find_none(&a, FindingKind::ContextHygiene),
        "0.36% of the tokens"
    );
}

#[test]
fn context_size_leaves_out_the_requests_of_the_flagged_sessions() {
    use Hy::*;
    // Three flagged sessions with requests of at least 200,000 tokens (the observed compaction window
    // replaces the documented one), and one session that is not flagged.
    let large = |id: &str| {
        hy(
            id,
            Source::ClaudeCode,
            "claude-h1",
            &[
                Req(50_000),
                Req(250_000),
                Compact,
                Req(60_000),
                Req(300_000),
                Compact,
                Req(70_000),
            ],
        )
    };
    let calm = hy(
        "calm",
        Source::ClaudeCode,
        "claude-h1",
        &[Req(100_000), Req(220_000), Req(240_000)],
    );
    let sessions = [large("a"), large("b"), large("c"), calm.clone()];
    let table = hygiene_prices();
    let hygiene = hygiene_saving(&sessions, &Period::default(), &table);
    assert_eq!(flagged(&sessions), ["a", "b", "c"]);
    let all = context_saving(&sessions, &Period::default(), &table);
    let only_calm = context_saving(std::slice::from_ref(&calm), &Period::default(), &table);
    let in_flagged = context_saving(&sessions[..3], &Period::default(), &table);
    assert_eq!(hygiene.overlap, in_flagged);
    assert_eq!(all.requests, only_calm.requests + in_flagged.requests);

    let mut r = report(vec![]);
    r.totals.requests = 18;
    r.totals.tokens = 10_000_000;
    let a = analyze_with(
        &r,
        &References::new(),
        &[],
        &all,
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &hygiene,
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::from_sessions(&sessions, &Period::default(), &table),
    );
    let size = find(&a, FindingKind::ContextSize);
    let hyg = find(&a, FindingKind::ContextHygiene);
    // Context size keeps the calm session only: 120,000 + 140,000.
    assert_eq!(size.impact.saving, Tokens::estimated(only_calm.tokens()));
    assert_eq!(only_calm.tokens(), 260_000);
    // ContextHygiene counts every request of a, b and c: 3 × (200,000 + 10,000 + 250,000 + 20,000).
    assert_eq!(hyg.impact.saving, Tokens::estimated(3 * 480_000));
    // No request in both: each session's requests are in exactly one of the two savings.
    let flagged_ids: Vec<&str> = hyg
        .items
        .iter()
        .filter_map(|i| i.session_id.as_deref())
        .collect();
    for se in &sessions {
        let in_hygiene = flagged_ids.contains(&se.session.id.as_str());
        let in_size = !in_hygiene
            && context_saving(std::slice::from_ref(se), &Period::default(), &table).requests > 0;
        assert!(in_hygiene != in_size, "{} is in one finding", se.session.id);
    }
    assert!(
        size.notes.iter().any(|n| n
            .starts_with("6 of those requests lie in the sessions of the Context hygiene finding")),
        "{:?}",
        size.notes
    );
    assert!(close(size.impact.saving_usd, only_calm.usd));

    // Without the finding (two flagged sessions only) Context size keeps all of them.
    let two = [large("a"), large("b"), calm];
    let a = analyze_with(
        &r,
        &References::new(),
        &[],
        &context_saving(&two, &Period::default(), &table),
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &hygiene_saving(&two, &Period::default(), &table),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::from_sessions(&two, &Period::default(), &table),
    );
    assert!(find_none(&a, FindingKind::ContextHygiene));
    assert_eq!(
        find(&a, FindingKind::ContextSize).impact.saving.count,
        context_saving(&two, &Period::default(), &table).tokens()
    );
}

/// A session of `requests` main-agent requests: the first quarter at `early` tokens, the last quarter
/// at `late`, the rest at their midpoint.
fn grown(id: &str, model: &str, requests: usize, early: u64, late: u64) -> SessionEvents {
    let quarter = requests / 4;
    let events: Vec<Hy> = (0..requests)
        .map(|i| {
            Hy::Req(if i < quarter {
                early
            } else if i >= requests - quarter {
                late
            } else {
                (early + late) / 2
            })
        })
        .collect();
    hy(id, Source::ClaudeCode, model, &events)
}

#[test]
fn strong_growth_without_a_compaction_lists_a_session_below_its_limit() {
    // 32,600 -> 116,000 (3.6 times) in 20 requests, never near the 200,000-token window.
    let g = grown("g", "claude-h1", 20, 32_600, 116_000);
    let h = hygiene_saving(
        std::slice::from_ref(&g),
        &Period::default(),
        &hygiene_prices(),
    );
    assert_eq!(h.sessions.len(), 1);
    let s = &h.sessions[0];
    assert_eq!(s.growth, Some((32_600, 116_000)));
    assert!(!s.near_limit);
    assert_eq!(s.compactions, 0);
    // Saving: the input above the first request (32,600) on every request: 5 × 0 + 10 × 41,700 + 5 × 83,400.
    assert_eq!(s.saved, 834_000);
    assert_eq!(h.saving.requests, 20);

    let more = [
        g.clone(),
        grown("h", "claude-h1", 20, 32_600, 116_000),
        grown("i", "claude-h1", 20, 32_600, 116_000),
    ];
    let a = hygiene_advice(&more);
    let f = find(&a, FindingKind::ContextHygiene);
    assert_eq!(f.items.len(), 3);
    assert!(
        f.items[0]
            .detail
            .contains("average context grew from 32,600 to 116,000 tokens (first to last quarter)"),
        "{}",
        f.items[0].detail
    );
    assert!(
        f.notes
            .iter()
            .any(|n| n.contains("grew at least 3.0 times")),
        "{:?}",
        f.notes
    );
}

#[test]
fn flat_short_or_small_sessions_are_not_listed_for_growth() {
    let flat = grown("flat", "claude-h1", 20, 50_000, 149_000);
    let few = grown("few", "claude-h1", 19, 20_000, 100_000);
    let small = grown("small", "claude-h1", 20, 10_000, 49_999);
    let exact = grown("exact", "claude-h1", 20, 20_000, 60_000);
    let boundary = grown("boundary", "claude-h1", 20, 16_666, 50_000);
    assert_eq!(flagged(&[flat, few, small]), Vec::<String>::new());
    assert_eq!(flagged(&[exact]), ["exact"], "exactly 3 times counts");
    assert_eq!(
        flagged(&[boundary]),
        ["boundary"],
        "exactly 50,000 tokens counts"
    );
}

#[test]
fn a_compaction_keeps_a_grown_session_out_of_the_growth_criterion() {
    let mut events = grown("c", "claude-h1", 20, 20_000, 100_000);
    events.events.insert(
        10,
        crate::model::Event {
            agent_id: None,
            at: None,
            kind: EventKind::Compaction,
        },
    );
    assert_eq!(flagged(&[events.clone()]), Vec::<String>::new());
    // Two compactions list it through the existing criterion, without a growth reason.
    events.events.insert(
        12,
        crate::model::Event {
            agent_id: None,
            at: None,
            kind: EventKind::Compaction,
        },
    );
    let h = hygiene_saving(&[events], &Period::default(), &hygiene_prices());
    assert_eq!(h.sessions.len(), 1);
    assert_eq!(h.sessions[0].growth, None);
}

#[test]
fn a_session_near_the_limit_that_also_grew_is_listed_once() {
    let both = grown("both", "claude-h1", 20, 20_000, 190_000);
    let h = hygiene_saving(&[both], &Period::default(), &hygiene_prices());
    assert_eq!(h.sessions.len(), 1);
    assert!(h.sessions[0].near_limit);
    assert_eq!(h.sessions[0].growth, Some((20_000, 190_000)));
}

#[test]
fn context_size_leaves_out_the_requests_of_the_growth_sessions() {
    // A model without a documented window, so the sessions are listed by growth alone and carry
    // requests of at least 200,000 tokens.
    let g = |id: &str| grown(id, "claude-h1-unknown", 20, 50_000, 300_000);
    let sessions = [g("a"), g("b"), g("c")];
    let table = hygiene_prices();
    let hygiene = hygiene_saving(&sessions, &Period::default(), &table);
    assert_eq!(flagged(&sessions), ["a", "b", "c"]);
    let all = context_saving(&sessions, &Period::default(), &table);
    assert!(all.requests > 0);
    assert_eq!(hygiene.overlap, all);
    let mut r = report(vec![]);
    r.totals.tokens = 10_000_000;
    let a = analyze_with(
        &r,
        &References::new(),
        &[],
        &all,
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &hygiene,
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::from_sessions(&sessions, &Period::default(), &table),
    );
    assert!(!find_none(&a, FindingKind::ContextHygiene));
    assert!(
        find_none(&a, FindingKind::ContextSize),
        "every request of the growth sessions moved to Context hygiene"
    );
}

#[test]
fn a_session_is_judged_whole_and_saves_on_the_requests_of_the_period() {
    use crate::analyzers::advice::test_support::{before_event, by_the_minute, from_event};
    let se = by_the_minute(compacted("twice"));
    let of = |p: Period| {
        let h = hygiene_saving(
            &p.up_to_end(std::slice::from_ref(&se)),
            &p,
            &hygiene_prices(),
        );
        let rows: Vec<_> = h
            .sessions
            .iter()
            .map(|s| (s.requests, s.compactions, s.first_tokens, s.saved))
            .collect();
        (rows, h.saving.tokens(), h.period_usd)
    };
    // Of the five requests, 60,000 and 30,000 lie in the period: 50,000 + 20,000 above the first
    // request of 10,000. They cost 90,000 × $0.10 per million.
    let (rows, saved, usd) = of(from_event(4));
    assert_eq!((rows, saved), (vec![(5, 2, 10_000, 70_000)], 70_000));
    assert!((usd - 0.009).abs() < 1e-12, "{usd}");
    // It goes on after the period: not judged there, its requests are still in the cost.
    let (rows, saved, usd) = of(before_event(6));
    assert_eq!((rows, saved), (vec![], 0));
    assert!((usd - 0.014).abs() < 1e-12, "{usd}");
}
