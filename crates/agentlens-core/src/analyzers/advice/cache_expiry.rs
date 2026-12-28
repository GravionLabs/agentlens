//! Cache expiry.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, share, short_tokens};
use crate::analyzers::advice::types::{
    CACHE_READ_WEIGHT, CACHE_WRITE_WEIGHT, Confidence, Finding, FindingKind, Impact, Item,
};
use crate::model::{EventKind, SessionEvents};
use crate::prices::PriceTable;
use crate::tokens::Tokens;
use std::path::PathBuf;

/// How long Anthropic keeps a prompt cache entry after its last use, by default: 5 minutes. A request after
/// a longer pause writes its context to the cache again instead of reading it (CacheExpiry).
pub const CACHE_TTL_5M: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// The longer lifetime of 1 hour, which a client opts into. A session has it when any of its requests
/// wrote tokens with it (`Usage::cache_write_1h`).
pub const CACHE_TTL_1H: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// One session in the input of the CacheExpiry finding.
#[derive(Debug, Clone, PartialEq)]
pub struct CacheExpirySession {
    pub id: String,
    pub project: Option<PathBuf>,
    /// The session's cache lifetime: [`CACHE_TTL_1H`] if any request wrote 1-hour tokens, else [`CACHE_TTL_5M`].
    pub ttl: std::time::Duration,
    /// Requests that came after a pause longer than `ttl` and wrote more than they read.
    pub requests: u64,
    /// The cache-write tokens of those requests: what was written again.
    pub tokens: u64,
    /// The shortest and the longest pause before such a request, in seconds.
    pub min_gap_secs: u64,
    pub max_gap_secs: u64,
    /// `false` if one of those requests was estimated, not reported.
    pub measured: bool,
    /// What writing again cost over reading, per request with the prices of its own model, in USD.
    pub usd: f64,
    /// The requests among them with a price for their model; `usd` covers only these.
    pub priced_requests: u64,
}

/// The input of the CacheExpiry finding.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CacheExpiryUse {
    /// The sessions with at least one expired request, the largest saving first.
    pub sessions: Vec<CacheExpirySession>,
    /// Requests left out because their model is not an Anthropic model ...
    pub skipped_models: u64,
    /// ... and because they or the request before them have no timestamp.
    pub skipped_untimed: u64,
}

/// The input of the CacheExpiry finding: per session the main-agent requests that came after a pause longer
/// than the session's cache lifetime and wrote more tokens than they read. The first request of a session
/// never counts, and neither do subagent requests, which have their own context. A request counts in the
/// period in which it was made; the one before it may lie before the period.
pub fn cache_expiry_use(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
) -> CacheExpiryUse {
    let mut out = CacheExpiryUse::default();
    for se in sessions {
        let one_hour = se
            .events
            .iter()
            .any(|e| matches!(&e.kind, EventKind::Usage(u) if u.cache_write_1h > 0));
        let ttl = if one_hour { CACHE_TTL_1H } else { CACHE_TTL_5M };
        let mut row = CacheExpirySession {
            id: se.session.id.clone(),
            project: se.session.project_dir.clone(),
            ttl,
            requests: 0,
            tokens: 0,
            min_gap_secs: u64::MAX,
            max_gap_secs: 0,
            measured: true,
            usd: 0.0,
            priced_requests: 0,
        };
        let mut previous: Option<Option<jiff::Timestamp>> = None;
        for e in &se.events {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            if u.subagent {
                continue;
            }
            let Some(before) = previous.replace(e.at) else {
                continue;
            };
            if !period.counts(&se.session, e) {
                continue;
            }
            let model = u.model.as_deref();
            if !model.is_some_and(|m| crate::prices::normalize(m).starts_with("claude")) {
                out.skipped_models += 1;
                continue;
            }
            let (Some(from), Some(to)) = (before, e.at) else {
                out.skipped_untimed += 1;
                continue;
            };
            let gap_ms = to.as_millisecond() - from.as_millisecond();
            if gap_ms <= ttl.as_millis() as i64 || u.cache_write <= u.cache_read {
                continue;
            }
            let gap = (gap_ms / 1000) as u64;
            row.requests += 1;
            row.tokens += u.cache_write;
            row.min_gap_secs = row.min_gap_secs.min(gap);
            row.max_gap_secs = row.max_gap_secs.max(gap);
            row.measured &= u.measured;
            if let Some(r) = model.and_then(|m| prices.rates(m, u.total_input())) {
                row.usd += u.cache_write as f64 * (r.cache_write - r.cache_read) / 1_000_000.0;
                row.priced_requests += 1;
            }
        }
        if row.requests > 0 {
            out.sessions.push(row);
        }
    }
    out.sessions.sort_by(|a, b| {
        b.usd
            .total_cmp(&a.usd)
            .then_with(|| b.tokens.cmp(&a.tokens))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Requests after the cache expired: the context was written again at the write price.
pub(super) fn add(
    input: &Inputs,
    findings: &mut Vec<(Finding, f64)>,
    cache_expiry: &CacheExpiryUse,
) {
    let total_tokens = input.total_tokens;
    if !cache_expiry.sessions.is_empty() {
        let rows = &cache_expiry.sessions;
        let tokens: u64 = rows.iter().map(|r| r.tokens).sum();
        let measured = rows.iter().all(|r| r.measured);
        let priced = rows.iter().any(|r| r.priced_requests > 0);
        let usd: f64 = rows.iter().map(|r| r.usd).sum();
        let unpriced: u64 = rows.iter().map(|r| r.requests - r.priced_requests).sum();
        let minutes = |secs: u64| (secs as f64 / 60.0).round() as u64;
        let count = |value: u64, one: &str, many: &str| {
            format!("{} {}", n(value), if value == 1 { one } else { many })
        };
        let items: Vec<Item> = rows
            .iter()
            .take(TOP)
            .map(|r| {
                let (lo, hi) = (minutes(r.min_gap_secs), minutes(r.max_gap_secs));
                let pauses = if lo == hi {
                    format!("{lo} min")
                } else {
                    format!("{lo}\u{2013}{hi} min")
                };
                Item {
                    name: r.id.clone(),
                    tokens: Tokens {
                        count: r.tokens,
                        measured: r.measured,
                    },
                    requests: r.requests,
                    detail: format!(
                        "{} after {} of {pauses}, {} tokens written again, TTL {} min",
                        count(r.requests, "request", "requests"),
                        if r.requests == 1 { "a pause" } else { "pauses" },
                        short_tokens(r.tokens),
                        r.ttl.as_secs() / 60
                    ),
                    referenced_by: Vec::new(),
                    session_id: Some(r.id.clone()),
                }
            })
            .collect();
        let total = Tokens {
            count: tokens,
            measured,
        };
        let mut f = finding(FindingKind::CacheExpiry, rows.len(), items, Some(total));
        f.share_of_total_tokens = share(tokens, total_tokens.count);
        f.impact = Impact {
            saving: total,
            saving_usd: priced.then_some(usd),
            confidence: Confidence::Inferred,
        };
        f.notes.push(
            "A request counts when it came more than the session's cache lifetime after the previous main-agent request and wrote more tokens than it read. The saving is those written tokens, in USD the difference between the write and the read price of the request's own model. It is inferred: the action shrinks the rewrite, it does not prove that it would not have happened."
                .to_owned(),
        );
        f.notes.push(format!(
            "The lifetime is {} minutes, or {} minutes for a session in which a request wrote tokens with the 1-hour lifetime. It is read from the client's own report where the client gives one (Claude Code) and assumed to be {} minutes elsewhere.",
            CACHE_TTL_5M.as_secs() / 60,
            CACHE_TTL_1H.as_secs() / 60,
            CACHE_TTL_5M.as_secs() / 60
        ));
        if rows.iter().any(|r| r.ttl == CACHE_TTL_1H) {
            f.notes.push(
                "The saving prices every written token at the 5-minute price. Writes with the 1-hour lifetime cost more, so the USD saving of such a session is a lower bound."
                    .to_owned(),
            );
        }
        if unpriced > 0 {
            f.notes.push(format!(
                "{} of the requests had no price for their model; their tokens are in the saving, not in the USD.",
                n(unpriced)
            ));
        }
        if cache_expiry.skipped_models > 0 {
            f.notes.push(format!(
                "Skipped, because the cache lifetime is not known: {} of models that are not Anthropic models.",
                count(cache_expiry.skipped_models, "request", "requests")
            ));
        }
        if cache_expiry.skipped_untimed > 0 {
            f.notes.push(format!(
                "Skipped, because the pause cannot be told: {} without a timestamp, or right after one without.",
                count(cache_expiry.skipped_untimed, "request", "requests")
            ));
        }
        f.notes.push(
            "The Context size saving counts the volume of a large context, this finding the price difference of writing it again. Both can name the same session; their savings are not additive."
                .to_owned(),
        );
        if !measured {
            f.notes
                .push("Some requests are estimated, not reported by the client.".to_owned());
        }
        let weight = tokens as f64 * (CACHE_WRITE_WEIGHT - CACHE_READ_WEIGHT);
        findings.push((f, weight));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze_with;
    use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::model_mix::ModelMixUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::{close, find, find_none, report};
    use crate::analyzers::advice::types::AdviceReport;
    use crate::model::{Source, Usage};
    use crate::references::References;

    /// $3.75 cache write, $0.30 cache read: the difference is $3.45 per million tokens.
    fn expiry_prices() -> PriceTable {
        PriceTable::parse(
            r#"{"claude-test": {"input": 3.0, "output": 15.0, "cache_write": 3.75, "cache_read": 0.3}}"#,
        )
        .unwrap()
    }

    /// One request: (seconds since the start or `None`, model, cache read, cache write, 1-hour write, subagent).
    type Timed<'a> = (Option<i64>, &'a str, u64, u64, u64, bool);

    fn timed(id: &str, reqs: &[Timed]) -> SessionEvents {
        use crate::model::{Event, Session};
        let start: jiff::Timestamp = "2026-10-03T12:00:00Z".parse().unwrap();
        SessionEvents {
            session: Session::new(id, Source::ClaudeCode),
            events: reqs
                .iter()
                .map(
                    |&(secs, model, cache_read, cache_write, cache_write_1h, subagent)| Event {
                        agent_id: None,
                        at: secs.map(|s| start + jiff::SignedDuration::from_secs(s)),
                        kind: EventKind::Usage(Usage {
                            model: Some(model.into()),
                            cache_read,
                            cache_write,
                            cache_write_1h,
                            subagent,
                            measured: true,
                            ..Usage::default()
                        }),
                    },
                )
                .collect(),
            warnings: Vec::new(),
        }
    }

    /// Two main-agent requests of `claude-test`, the second after `gap` seconds with a rewritten context.
    fn after_gap(gap: i64) -> SessionEvents {
        timed(
            "s",
            &[
                (Some(0), "claude-test", 0, 100_000, 0, false),
                (Some(gap), "claude-test", 1_000, 100_000, 0, false),
            ],
        )
    }

    fn expiry_advice(sessions: &[SessionEvents]) -> AdviceReport {
        analyze_with(
            &report(vec![]),
            &References::new(),
            &[],
            &ContextSaving::default(),
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &cache_expiry_use(sessions, &Period::default(), &expiry_prices()),
            &StuckUse::default(),
            &Pricing::default(),
        )
    }

    #[test]
    fn a_pause_longer_than_five_minutes_expires_the_cache_and_the_first_request_never_does() {
        let below = cache_expiry_use(&[after_gap(299)], &Period::default(), &expiry_prices());
        let exactly = cache_expiry_use(&[after_gap(300)], &Period::default(), &expiry_prices());
        let above = cache_expiry_use(&[after_gap(301)], &Period::default(), &expiry_prices());
        assert!(below.sessions.is_empty() && exactly.sessions.is_empty());
        let row = &above.sessions[0];
        assert_eq!((row.requests, row.tokens), (1, 100_000));
        assert_eq!(row.ttl, CACHE_TTL_5M);
        assert_eq!((row.min_gap_secs, row.max_gap_secs), (301, 301));
    }

    #[test]
    fn a_session_that_wrote_one_hour_tokens_has_a_one_hour_lifetime() {
        let session = |gap: i64| {
            timed(
                "s",
                &[
                    (Some(0), "claude-test", 0, 100_000, 100_000, false),
                    (Some(gap), "claude-test", 1_000, 100_000, 100_000, false),
                ],
            )
        };
        let thirty = cache_expiry_use(&[session(30 * 60)], &Period::default(), &expiry_prices());
        let seventy = cache_expiry_use(&[session(70 * 60)], &Period::default(), &expiry_prices());
        assert!(thirty.sessions.is_empty());
        assert_eq!(seventy.sessions[0].ttl, CACHE_TTL_1H);
        assert_eq!(seventy.sessions[0].requests, 1);
    }

    #[test]
    fn a_request_that_mostly_read_the_cache_is_not_expired() {
        let s = timed(
            "s",
            &[
                (Some(0), "claude-test", 0, 100_000, 0, false),
                (Some(3_600), "claude-test", 90_000, 90_000, 0, false),
            ],
        );
        assert!(
            cache_expiry_use(&[s], &Period::default(), &expiry_prices())
                .sessions
                .is_empty()
        );
    }

    #[test]
    fn other_models_and_requests_without_a_timestamp_are_skipped_and_counted() {
        let s = timed(
            "s",
            &[
                (Some(0), "claude-test", 0, 100_000, 0, false),
                (Some(1_000), "gpt-test", 0, 100_000, 0, false),
                (None, "claude-test", 0, 100_000, 0, false),
                (Some(3_000), "claude-test", 0, 100_000, 0, false),
            ],
        );
        let out = cache_expiry_use(&[s], &Period::default(), &expiry_prices());
        assert_eq!(out.skipped_models, 1);
        // The request without a timestamp, and the one after it (its predecessor has none).
        assert_eq!(out.skipped_untimed, 2);
        assert!(out.sessions.is_empty());
    }

    #[test]
    fn subagent_requests_are_ignored_and_do_not_reset_the_pause() {
        let s = timed(
            "s",
            &[
                (Some(0), "claude-test", 0, 100_000, 0, false),
                (Some(400), "claude-test", 0, 50_000, 0, true),
                (Some(500), "claude-test", 1_000, 100_000, 0, false),
            ],
        );
        let row = cache_expiry_use(&[s], &Period::default(), &expiry_prices())
            .sessions
            .remove(0);
        // The main agent paused 500 s; the subagent request at 400 s neither counts nor shortens it.
        assert_eq!(
            (row.requests, row.tokens, row.min_gap_secs),
            (1, 100_000, 500)
        );
    }

    #[test]
    fn the_finding_prices_the_difference_between_write_and_read_of_each_model() {
        let s = timed(
            "sess-1",
            &[
                (Some(0), "claude-test", 0, 200_000, 0, false),
                (Some(420), "claude-test", 0, 200_000, 0, false),
                (Some(420 + 5_700), "claude-test", 0, 100_000, 0, false),
                (Some(420 + 5_700 + 10), "other-model", 0, 100_000, 0, false),
            ],
        );
        let a = expiry_advice(&[s]);
        let f = find(&a, FindingKind::CacheExpiry);
        assert_eq!(f.count, 1);
        assert_eq!(f.impact.saving, Tokens::measured(300_000));
        assert_eq!(f.impact.confidence, Confidence::Inferred);
        // (200,000 + 100,000) × ($3.75 - $0.30) / M = $1.035
        assert!(close(f.impact.saving_usd, 1.035));
        let item = &f.items[0];
        assert_eq!(item.name, "sess-1");
        assert_eq!(item.session_id.as_deref(), Some("sess-1"));
        assert_eq!(item.requests, 2);
        assert_eq!(
            item.detail,
            "2 requests after pauses of 7\u{2013}95 min, 300.0k tokens written again, TTL 5 min"
        );
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("1 request of models that are not Anthropic"))
        );
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("assumed to be 5 minutes elsewhere"))
        );
        assert!(!f.notes.iter().any(|n| n.contains("lower bound")));
    }

    #[test]
    fn a_one_hour_session_says_that_its_saving_is_a_lower_bound() {
        let s = timed(
            "s",
            &[
                (Some(0), "claude-test", 0, 100_000, 100_000, false),
                (Some(4_200), "claude-test", 0, 100_000, 100_000, false),
            ],
        );
        let a = expiry_advice(&[s]);
        let f = find(&a, FindingKind::CacheExpiry);
        assert!(f.notes.iter().any(|n| n.contains("lower bound")));
        assert!(f.items[0].detail.ends_with("TTL 60 min"));
    }

    #[test]
    fn no_expired_request_no_cache_expiry_finding() {
        assert!(find_none(
            &expiry_advice(&[after_gap(299)]),
            FindingKind::CacheExpiry
        ));
    }

    #[test]
    fn a_pause_that_began_before_the_period_counts_with_the_request_after_it() {
        let se = after_gap(600);
        let period = |since, until| Period { since, until };
        let second = se.events[1].at;
        let of = |p: Period| {
            cache_expiry_use(
                &p.up_to_end(std::slice::from_ref(&se)),
                &p,
                &expiry_prices(),
            )
        };
        let inside = of(period(second, None));
        assert_eq!(
            (inside.sessions[0].requests, inside.sessions[0].tokens),
            (1, 100_000)
        );
        assert_eq!(of(period(None, second)), CacheExpiryUse::default());
    }
}
