//! Context size.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{finding, n, session_label, share};
use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
use crate::analyzers::advice::types::{Confidence, Finding, FindingKind, Impact, Item, Split};
use crate::analyzers::skills::LARGE_CONTEXT_TOKENS;
use crate::model::{EventKind, SessionEvents, Usage};
use crate::prices::PriceTable;
use crate::tokens::Tokens;

/// What starting fresh sessions could have saved: on every main-agent request with at least
/// [`LARGE_CONTEXT_TOKENS`] of input, the input above the size of its session's first main-agent request.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ContextSaving {
    /// The saved tokens, split in each request's own input : cache read : cache write ratio.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// The main-agent requests with at least `LARGE_CONTEXT_TOKENS` of input.
    pub requests: u64,
    /// The saving of the priced requests, each priced with its own model.
    pub usd: f64,
    /// Requests with a saving, with and without a price for their model.
    pub priced_requests: u64,
    pub unpriced_requests: u64,
    /// The part of the saved tokens on requests without a price for their model, split like the rest;
    /// [`analyze_with`](crate::analyzers::advice::analyze_with) prices it with the period's average [`Pricing`](crate::analyzers::advice::Pricing).
    pub unpriced_input: u64,
    pub unpriced_cache_read: u64,
    pub unpriced_cache_write: u64,
}

impl ContextSaving {
    pub fn tokens(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    /// What is left after taking away `other`, a part of the same requests.
    pub(super) fn without(&self, other: &ContextSaving) -> ContextSaving {
        ContextSaving {
            input: self.input.saturating_sub(other.input),
            cache_read: self.cache_read.saturating_sub(other.cache_read),
            cache_write: self.cache_write.saturating_sub(other.cache_write),
            requests: self.requests.saturating_sub(other.requests),
            usd: (self.usd - other.usd).max(0.0),
            priced_requests: self.priced_requests.saturating_sub(other.priced_requests),
            unpriced_requests: self
                .unpriced_requests
                .saturating_sub(other.unpriced_requests),
            unpriced_input: self.unpriced_input.saturating_sub(other.unpriced_input),
            unpriced_cache_read: self
                .unpriced_cache_read
                .saturating_sub(other.unpriced_cache_read),
            unpriced_cache_write: self
                .unpriced_cache_write
                .saturating_sub(other.unpriced_cache_write),
        }
    }
}

/// The saving of the Context size finding, from the requests the skill report does not keep.
///
/// [`analyze_with`](crate::analyzers::advice::analyze_with) takes away the requests that the ContextHygiene finding counts when it shows that
/// finding ([`ContextHygieneUse::overlap`]), so that nothing is counted twice.
pub fn context_saving(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
) -> ContextSaving {
    let mut out = ContextSaving::default();
    for se in sessions {
        add_growth_saving(&mut out, se, period, prices, LARGE_CONTEXT_TOKENS);
    }
    out
}

/// Adds to `out` the saving of one session: on every main-agent request of the period with at least `min` tokens of
/// input, the input above the size of the session's first main-agent request, split in the request's own
/// input : cache read : cache write ratio and priced with its own model. The first request is the real
/// one, also when it lies before the period. Returns the saved tokens and
/// whether all requests behind them were measured.
pub(super) fn add_growth_saving(
    out: &mut ContextSaving,
    se: &SessionEvents,
    period: &Period,
    prices: &PriceTable,
    min: u64,
) -> (u64, bool) {
    let mut tokens = 0;
    let mut measured = true;
    let mut first: Option<u64> = None;
    for (e, u) in se.events.iter().filter_map(|e| match &e.kind {
        EventKind::Usage(u) if !u.subagent => Some((e, u)),
        _ => None,
    }) {
        let total = u.total_input();
        let start = *first.get_or_insert(total);
        if total < min || !period.counts(&se.session, e) {
            continue;
        }
        out.requests += 1;
        let saved = total.saturating_sub(start);
        if saved == 0 {
            continue;
        }
        tokens += saved;
        measured &= u.measured;
        let part = |class: u64| (u128::from(saved) * u128::from(class) / u128::from(total)) as u64;
        let (input, cache_write) = (part(u.input), part(u.cache_write));
        let saved_usage = Usage {
            model: u.model.clone(),
            input,
            cache_write,
            cache_read: saved - input - cache_write,
            ..Usage::default()
        };
        out.input += saved_usage.input;
        out.cache_read += saved_usage.cache_read;
        out.cache_write += saved_usage.cache_write;
        match u
            .model
            .as_deref()
            .and_then(|m| prices.compute(m, &saved_usage))
        {
            Some(usd) => {
                out.usd += usd;
                out.priced_requests += 1;
            }
            None => {
                out.unpriced_requests += 1;
                out.unpriced_input += saved_usage.input;
                out.unpriced_cache_read += saved_usage.cache_read;
                out.unpriced_cache_write += saved_usage.cache_write;
            }
        }
    }
    (tokens, measured)
}

/// The scale of it all: the context of every request, not the skills.
pub(super) fn add(
    input: &Inputs,
    findings: &mut Vec<(Finding, f64)>,
    context: &ContextSaving,
    hygiene: &ContextHygieneUse,
    show_hygiene: bool,
) {
    let report = input.report;
    let pricing = input.pricing;
    let context = if show_hygiene {
        context.without(&hygiene.overlap)
    } else {
        *context
    };

    // The scale of it all: the context of every request, not the skills.
    let totals = &report.totals;
    if let Some(average) = totals.context_tokens.checked_div(totals.requests) {
        let items: Vec<Item> = totals
            .largest_sessions
            .iter()
            .map(|c| Item {
                name: session_label(c.project.as_deref(), &c.id),
                tokens: Tokens {
                    count: c.average_context,
                    measured: totals.measured,
                },
                requests: c.requests,
                detail: format!(
                    "{} tokens per request on average over {} requests",
                    n(c.average_context),
                    n(c.requests)
                ),
                referenced_by: Vec::new(),
                session_id: Some(c.id.clone()),
            })
            .collect();
        let mut f = finding(
            FindingKind::ContextSize,
            report.sessions as usize,
            items,
            Some(Tokens {
                count: totals.context_tokens,
                measured: totals.measured,
            }),
        );
        f.share_of_total_tokens = share(totals.context_tokens, totals.tokens);
        let pct = |part: u64| share(part, totals.requests).unwrap_or(0.0) * 100.0;
        f.notes.push(format!(
            "The average request carried {} tokens of context. {:.1}% of the {} requests had at least {} tokens; subagents made {:.1}% of the requests.",
            n(average),
            pct(totals.large_context_requests),
            n(totals.requests),
            n(LARGE_CONTEXT_TOKENS),
            pct(totals.subagent_requests),
        ));
        f.notes.push(
            "`total` is the input size of all requests added up (most of it served from the cache); the listed sessions are those with the largest average context."
                .to_owned(),
        );
        if !totals.measured {
            f.notes
                .push("Some requests are estimated, not reported by the client.".to_owned());
        }
        let saved = context.tokens();
        let split = Split {
            input: context.input as f64,
            cache_read: context.cache_read as f64,
            cache_write: context.cache_write as f64,
        };
        // A request with a price for its model is priced with it; one without at the period's average
        // per token class, split in its own ratio. No USD only when the period has no price at all.
        let unpriced = Split {
            input: context.unpriced_input as f64,
            cache_read: context.unpriced_cache_read as f64,
            cache_write: context.unpriced_cache_write as f64,
        };
        f.impact = Impact {
            saving: Tokens::estimated(saved),
            saving_usd: (context.priced_requests > 0 || pricing.is_priced())
                .then(|| context.usd + pricing.usd(&unpriced).unwrap_or(0.0)),
            confidence: Confidence::Inferred,
        };
        f.notes.push(format!(
            "The saving assumes that the work on requests of at least {} tokens could have run in a fresh session, at the size of the session's first request; it is inferred.",
            n(LARGE_CONTEXT_TOKENS)
        ));
        if show_hygiene && hygiene.overlap.requests > 0 {
            f.notes.push(format!(
                "{} of those requests lie in the sessions of the Context hygiene finding; they are left out here, that finding counts them.",
                n(hygiene.overlap.requests)
            ));
        }
        if saved > 0 && context.unpriced_requests > 0 {
            f.notes.push(if pricing.is_priced() {
                format!(
                    "{} of the requests with a saving had no price for their model; they are priced at the period's average price per token class.",
                    n(context.unpriced_requests)
                )
            } else {
                format!(
                    "{} of the requests with a saving had no price for their model; their tokens are in the saving, not in the USD.",
                    n(context.unpriced_requests)
                )
            });
        }
        findings.push((f, split.weight()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::model_mix::ModelMixUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::{by_the_minute, from_event};
    use crate::analyzers::advice::test_support::{
        close, find, priced, prices, report, requests, skill,
    };
    use crate::analyzers::advice::{analyze, analyze_with};
    use crate::references::References;

    #[test]
    fn context_size_puts_the_work_in_proportion() {
        use crate::analyzers::skills::{PeriodTotals, SessionContext};
        let mut unused = skill("idle", true, 0, 0, (100, 10_000));
        unused.baseline.tokens = Tokens::measured(10_000);
        let mut r = report(vec![unused]);
        r.totals = PeriodTotals {
            requests: 100,
            subagent_requests: 10,
            tokens: 1_000_000,
            context_tokens: 900_000,
            large_context_requests: 25,
            measured: true,
            largest_sessions: vec![SessionContext {
                id: "s1".into(),
                project: None,
                requests: 60,
                average_context: 250_000,
            }],
            ..PeriodTotals::default()
        };
        let a = analyze(&r);
        assert_eq!(a.total_tokens, Tokens::measured(1_000_000));
        let idle = find(&a, FindingKind::UnusedSkills);
        assert_eq!(idle.share_of_total_tokens, Some(0.01));
        let c = find(&a, FindingKind::ContextSize);
        assert_eq!(c.total, Some(Tokens::measured(900_000)));
        assert_eq!(c.share_of_total_tokens, Some(0.9));
        assert_eq!(c.items[0].name, "(no project) · s1");
        assert_eq!(c.items[0].session_id.as_deref(), Some("s1"));
        assert!(c.items[0].tokens.measured);
        assert_eq!(c.count, 3, "the sessions analyzed, not the ones listed");
        assert!(c.notes[0].contains("9,000 tokens"), "{:?}", c.notes);
        assert!(c.notes[0].contains("25.0%"), "{:?}", c.notes);
        assert!(c.notes[0].contains("10.0%"), "{:?}", c.notes);
        assert!(c.action.contains("fresh session"));
    }

    #[test]
    fn context_size_names_a_session_by_project_folder_and_id_start() {
        use crate::analyzers::skills::{PeriodTotals, SessionContext};
        let session = |id: &str, project: Option<&str>| SessionContext {
            id: id.into(),
            project: project.map(Into::into),
            requests: 10,
            average_context: 9_000,
        };
        let mut r = report(vec![skill("idle", true, 0, 0, (10, 100))]);
        r.totals = PeriodTotals {
            requests: 30,
            tokens: 100_000,
            context_tokens: 90_000,
            measured: true,
            largest_sessions: vec![
                session(
                    "cad3c7a2-f626-4332-b1af-29291ebd5c7b",
                    Some("/work/demo/shop/"),
                ),
                session("0123456789", Some("C:\\work\\api")),
                session("abcdef12-0000", None),
            ],
            ..PeriodTotals::default()
        };
        let a = analyze(&r);
        let c = find(&a, FindingKind::ContextSize);
        assert_eq!(c.items[0].name, "shop · cad3c7a2");
        assert_eq!(
            c.items[0].session_id.as_deref(),
            Some("cad3c7a2-f626-4332-b1af-29291ebd5c7b")
        );
        assert_eq!(c.items[1].name, "api · 01234567");
        assert_eq!(c.items[2].name, "(no project) · abcdef12");
    }

    #[test]
    fn no_requests_no_context_finding() {
        let a = analyze(&report(vec![skill("idle", true, 0, 0, (10, 100))]));
        assert!(
            a.findings
                .iter()
                .all(|f| f.kind != FindingKind::ContextSize)
        );
        assert_eq!(a.findings[0].share_of_total_tokens, None);
    }

    #[test]
    fn estimated_requests_are_marked_and_the_carry_gets_a_share() {
        use crate::analyzers::skills::{PeriodTotals, SessionContext};
        let mut big = skill("big", true, 1, 0, (10, 1_000));
        big.carry.tokens = Tokens::estimated(5_000);
        big.carry.requests = 40;
        let mut r = report(vec![big]);
        r.totals = PeriodTotals {
            requests: 10,
            tokens: 100_000,
            context_tokens: 90_000,
            measured: false,
            largest_sessions: vec![SessionContext {
                id: "s1".into(),
                project: None,
                requests: 10,
                average_context: 9_000,
            }],
            ..PeriodTotals::default()
        };
        let a = analyze(&r);
        let bodies = find(&a, FindingKind::LargeBodies);
        assert_eq!(bodies.total, Some(Tokens::estimated(5_000)));
        assert_eq!(bodies.share_of_total_tokens, Some(0.05));
        let costly = find(&a, FindingKind::CostlyDescriptions);
        assert!(costly.share_of_total_tokens.is_some());
        let c = find(&a, FindingKind::ContextSize);
        assert!(!c.total.unwrap().measured);
        assert!(!c.items[0].tokens.measured);
        assert!(c.notes.iter().any(|n| n.contains("estimated")));
        assert_eq!(a.findings.last().unwrap().kind, FindingKind::ContextSize);
    }

    #[test]
    fn context_saving_counts_the_input_above_the_first_request_of_the_session() {
        let sessions = [
            requests(
                "s1",
                &[
                    ("test-model", 50_000, 0, 0, false),
                    // Below the threshold: nothing.
                    ("test-model", 1_000, 150_000, 0, false),
                    // A subagent's large request is not the main context.
                    ("test-model", 0, 400_000, 0, true),
                    // 250,000 - 50,000 = 200,000, split 10k : 230k : 10k of 250k.
                    ("test-model", 10_000, 230_000, 10_000, false),
                    // No price: counted, not priced. 300,000 - 50,000 = 250,000, all cache read.
                    ("other-model", 0, 300_000, 0, false),
                ],
            ),
            // Starts large and stays below its start: nothing to save.
            requests(
                "s2",
                &[
                    ("test-model", 0, 300_000, 0, false),
                    ("test-model", 0, 250_000, 0, false),
                ],
            ),
        ];
        let c = context_saving(&sessions, &Period::default(), &prices());
        assert_eq!(c.requests, 4, "main-agent requests of at least 200,000");
        assert_eq!(
            (c.input, c.cache_read, c.cache_write),
            (8_000, 184_000 + 250_000, 8_000)
        );
        assert_eq!(c.tokens(), 450_000);
        assert_eq!((c.priced_requests, c.unpriced_requests), (1, 1));
        assert_eq!(
            (
                c.unpriced_input,
                c.unpriced_cache_read,
                c.unpriced_cache_write
            ),
            (0, 250_000, 0)
        );
        // 8,000 × $2 + 184,000 × $0.10 + 8,000 × $2.50 per M
        assert!((c.usd - 0.0544).abs() < 1e-9, "{}", c.usd);

        let mut r = report(vec![]);
        r.totals.requests = 7;
        let a = priced(&r, &[], &c);
        let f = find(&a, FindingKind::ContextSize);
        assert_eq!(f.impact.saving, Tokens::estimated(450_000));
        assert_eq!(f.impact.confidence, Confidence::Inferred);
        // The unpriced 250,000 cache read at the period average of $0.50: 0.0544 + 0.125.
        assert!(
            close(f.impact.saving_usd, 0.1794),
            "{:?}",
            f.impact.saving_usd
        );
        assert!(f.notes.iter().any(|n| n.contains("it is inferred")));
        assert!(f.notes.iter().any(|n| n.starts_with(
            "1 of the requests with a saving had no price for their model; they are priced at the period's average"
        )));
    }

    #[test]
    fn a_context_saving_on_unpriced_models_is_priced_at_the_period_average_and_ranks_by_it() {
        // Only a model without a price: 260,000 - 20,000 = 240,000 saved, split in the request's own
        // 26k : 208k : 26k ratio.
        let c = context_saving(
            &[requests(
                "s",
                &[
                    ("other-model", 20_000, 0, 0, false),
                    ("other-model", 26_000, 208_000, 26_000, false),
                ],
            )],
            &Period::default(),
            &prices(),
        );
        assert_eq!((c.priced_requests, c.unpriced_requests), (0, 1));
        assert_eq!(
            (
                c.unpriced_input,
                c.unpriced_cache_read,
                c.unpriced_cache_write
            ),
            (24_000, 192_000, 24_000)
        );
        // An unused skill of 400,000 listing tokens: more tokens, but 400,000 × $0.50 = $0.20.
        let mut r = report(vec![skill("idle", true, 0, 0, (20_000, 400_000))]);
        r.totals.requests = 2;
        let a = priced(&r, &[], &c);
        let f = find(&a, FindingKind::ContextSize);
        assert_eq!(f.impact.saving, Tokens::estimated(240_000));
        // 24,000 × $3 + 192,000 × $0.50 + 24,000 × $3.75 per M = 0.072 + 0.096 + 0.09.
        assert!(
            close(f.impact.saving_usd, 0.258),
            "{:?}",
            f.impact.saving_usd
        );
        let kinds: Vec<FindingKind> = a.findings.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [FindingKind::ContextSize, FindingKind::UnusedSkills]);
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("priced at the period's average"))
        );
        // Ranked by that USD: 600,000 listing tokens × $0.50 = $0.30 outranks it.
        let mut r = report(vec![skill("idle", true, 0, 0, (20_000, 600_000))]);
        r.totals.requests = 2;
        let kinds: Vec<FindingKind> = priced(&r, &[], &c)
            .findings
            .iter()
            .map(|f| f.kind)
            .collect();
        assert_eq!(kinds, [FindingKind::UnusedSkills, FindingKind::ContextSize]);

        // Without any price in the period: no USD, the tokens still counted.
        let a = analyze_with(
            &r,
            &References::new(),
            &[],
            &c,
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::default(),
        );
        let f = find(&a, FindingKind::ContextSize);
        assert_eq!(f.impact.saving_usd, None);
        assert!(f.notes.iter().any(|n| n.contains("not in the USD")));
    }

    #[test]
    fn a_session_whose_large_requests_stay_below_its_start_saves_nothing() {
        let c = context_saving(
            &[requests(
                "s",
                &[
                    ("test-model", 0, 320_000, 0, false),
                    ("test-model", 0, 210_000, 0, false),
                    ("test-model", 0, 320_000, 0, false),
                ],
            )],
            &Period::default(),
            &prices(),
        );
        assert_eq!(c.requests, 3);
        assert_eq!(c.tokens(), 0);
        let mut r = report(vec![]);
        r.totals.requests = 3;
        let a = priced(&r, &[], &c);
        let f = find(&a, FindingKind::ContextSize);
        assert_eq!(f.impact.saving.count, 0);
        assert_eq!(
            f.impact.saving_usd,
            Some(0.0),
            "priced period, nothing to price"
        );
    }

    #[test]
    fn a_large_request_in_the_period_is_compared_with_the_real_first_request() {
        let se = by_the_minute(requests(
            "s",
            &[
                ("test-model", 0, 50_000, 0, false),
                ("test-model", 0, 210_000, 0, false),
                ("test-model", 0, 250_000, 0, false),
            ],
        ));
        // 250,000 - 50,000; the request of 210,000 lies before the period.
        let c = context_saving(&[se], &from_event(2), &prices());
        assert_eq!((c.requests, c.tokens()), (1, 200_000));
    }
}
