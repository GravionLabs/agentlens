//! Findings that say what to change to save tokens, made from the skill report.
//!
//! No model is involved: every finding has a fixed kind, a fixed explanation and the numbers it rests on,
//! each with the flag that says whether it was measured. The CLI, the application and the MCP server show
//! the same findings, so an agent that gets them only has to explain and act, not to recompute.

mod cache_expiry;
mod common;
mod context_hygiene;
mod context_size;
mod costly_descriptions;
mod delegation;
mod large_bodies;
mod large_context;
mod mcp_servers;
mod model_mix;
mod no_outcome;
mod pricing;
mod retry_loops;
mod skill_quality;
mod stuck_session;
#[cfg(test)]
mod test_support;
mod types;
mod unused_skills;
mod used_but_not_installed;

pub use cache_expiry::{
    CACHE_TTL_1H, CACHE_TTL_5M, CacheExpirySession, CacheExpiryUse, cache_expiry_use,
};
pub use common::TOP;
pub(crate) use common::n;
pub use context_hygiene::{
    CLEAR_PROXY_SECONDS, CONTEXT_GROWTH_FACTOR, ContextHygieneUse, HygieneSession,
    MANY_COMPACTIONS, MIN_GROWTH_LATE_TOKENS, MIN_GROWTH_REQUESTS, MIN_HYGIENE_SESSIONS,
    MIN_HYGIENE_SHARE, hygiene_saving,
};
pub use context_size::{ContextSaving, context_saving};
pub use costly_descriptions::DESCRIPTION_TARGET_TOKENS;
pub use delegation::{
    DELEGATING_SOURCES, DELEGATION_MAX_SHARE, DelegationSession, DelegationSource, DelegationUse,
    MIN_DELEGATION_REQUESTS, delegation_use,
};
pub use large_bodies::BODY_TARGET_TOKENS;
pub use large_context::MIN_FOLLOW_ON_REQUESTS;
pub use mcp_servers::{McpServerUse, mcp_servers};
pub use model_mix::{
    MIN_MODEL_MIX_REQUESTS, MIN_MODEL_MIX_SHARE, MixBasis, ModelMixRow, ModelMixUse,
    SMALL_CONTEXT_TOKENS, SMALL_OUTPUT_TOKENS, model_mix_saving,
};
pub use no_outcome::{
    MIN_NO_OUTCOME_SESSIONS, MIN_NO_OUTCOME_SHARE, NO_OUTCOME_MIN_FILES_WRITTEN,
    NO_OUTCOME_MIN_REQUESTS, NoOutcomeSession, NoOutcomeUse, no_outcome_use,
};
pub use pricing::{Pricing, period_totals};
pub use retry_loops::{RetryLoopUse, RetryToolUse, retry_saving};
pub use skill_quality::{
    MIN_COMPACTION_SHARE, MIN_COMPACTIONS_SOON, MIN_ERROR_RATE_FACTOR, MIN_FOLLOW_ON_ERRORS,
    MIN_FOLLOW_ON_RETRY_LOOPS, MIN_MISFIRE_SHARE, MIN_MISFIRES, MIN_REPEAT_LOADS,
    MIN_USER_ONLY_STARTS, USER_ONLY_SIGNAL,
};
pub use stuck_session::{
    STUCK_ERROR_RATE, STUCK_MIN_ERRORS, STUCK_MIN_REQUESTS, STUCK_REPEATED_WRITES,
    STUCK_REQUEST_FACTOR, StuckSession, StuckUse, stuck_use,
};
pub use types::{
    AdviceReport, CACHE_READ_WEIGHT, CACHE_WRITE_WEIGHT, Confidence, Finding, FindingKind,
    INPUT_WEIGHT, Impact, Item,
};

use crate::analyzers::advice::types::Split;
use crate::analyzers::skills::{SkillReport, SkillStats};
use crate::references::References;
use crate::tokens::Tokens;

/// What every finding is built from.
struct Inputs<'a> {
    report: &'a SkillReport,
    installed: Vec<&'a SkillStats>,
    baseline_total: Tokens,
    total_tokens: Tokens,
    listing_note: Option<String>,
    pricing: &'a Pricing,
}

impl Inputs<'_> {
    fn unpriced_note(&self, f: &mut Finding) {
        let pricing = self.pricing;
        if f.impact.saving.count > 0 && pricing.is_priced() && pricing.unpriced_requests > 0 {
            f.notes.push(format!(
                "The USD saving uses the average price per token class of the period; {} {} without a price {} left out of it.",
                n(pricing.unpriced_requests),
                if pricing.unpriced_requests == 1 { "request" } else { "requests" },
                if pricing.unpriced_requests == 1 { "is" } else { "are" },
            ));
        }
    }

    /// A saving that is all listing tokens, priced as cache read.
    fn listing_impact(&self, saving: Tokens, confidence: Confidence) -> (Impact, f64) {
        let pricing = self.pricing;
        let split = Split::cache_read(saving.count);
        (
            Impact {
                saving,
                saving_usd: pricing.usd(&split),
                confidence,
            },
            split.weight(),
        )
    }
}

fn estimate_note() -> String {
    "Description sizes are estimates (characters / 4); `--exact` counts them with the Anthropic API."
        .to_owned()
}

fn confidence_of(t: Tokens) -> Confidence {
    if t.measured {
        Confidence::Measured
    } else {
        Confidence::Estimated
    }
}

/// The findings without references, MCP servers, requests or prices (for tests).
pub fn analyze(report: &SkillReport) -> AdviceReport {
    analyze_with(
        report,
        &References::new(),
        &[],
        &ContextSaving::default(),
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &ContextHygieneUse::default(),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::default(),
    )
}

/// Like [`analyze`], and marks the unused skills that an agent, a command or a skill names, adds the MCP
/// servers, and gives every finding its impact, priced with `pricing` (the Context size finding with
/// the prices of `context`). The findings come ranked by that impact.
#[allow(clippy::too_many_arguments)]
pub fn analyze_with(
    report: &SkillReport,
    references: &References,
    mcp: &[McpServerUse],
    context: &ContextSaving,
    retries: &RetryLoopUse,
    model_mix: &ModelMixUse,
    hygiene: &ContextHygieneUse,
    delegation: &DelegationUse,
    no_outcome: &NoOutcomeUse,
    cache_expiry: &CacheExpiryUse,
    stuck: &StuckUse,
    pricing: &Pricing,
) -> AdviceReport {
    let installed: Vec<&SkillStats> = report.skills.iter().filter(|s| s.in_inventory).collect();
    let baseline_total = Tokens {
        count: installed.iter().map(|s| s.baseline.tokens.count).sum(),
        measured: !installed.is_empty() && installed.iter().all(|s| s.baseline.tokens.measured),
    };
    let total_tokens = Tokens {
        count: report.totals.tokens,
        measured: report.totals.measured,
    };
    // The client's own listing is the whole truth about what it sent; the baseline covers only the skills
    // AgentLens has a file for. Say so where the numbers appear.
    let listing_note = {
        let t = &report.totals;
        let per_session = t.listing_tokens.count.checked_div(t.listing_sessions);
        let per_request = baseline_total.count.checked_div(t.requests);
        match (per_session, per_request) {
            (Some(listed), Some(computed)) if t.listing_sessions > 0 && computed > 0 => {
                Some(format!(
                    "The client reported skill listings of {}{} tokens per session on average ({} sessions); the {} installed skills AgentLens found cost {} tokens per request. The listing also holds skills AgentLens has no file for (built into the client, supplied by plugins or the account); the files may also have changed since the session. So the two do not add up. Use the context view for what the client sent.",
                    if t.listing_tokens.measured { "" } else { "~" },
                    n(listed),
                    n(t.listing_sessions),
                    installed.len(),
                    n(computed),
                ))
            }
            _ => None,
        }
    };
    let input = Inputs {
        report,
        installed,
        baseline_total,
        total_tokens,
        listing_note,
        pricing,
    };
    // Each finding with the weight of its saving for the order without prices.
    let mut findings: Vec<(Finding, f64)> = Vec::new();
    // The order of the calls is the order of findings that rank equally.
    unused_skills::add(&input, &mut findings, references);
    unused_skills::add_loaded_by_hand(&input, &mut findings);
    costly_descriptions::add(&input, &mut findings);
    used_but_not_installed::add(&input, &mut findings);
    large_bodies::add(&input, &mut findings);
    large_context::add(&input, &mut findings);
    mcp_servers::add(&input, &mut findings, mcp);
    // Context hygiene is weighed first: Context size leaves out the requests of its sessions.
    let assessment = context_hygiene::assess(&input, hygiene);
    context_size::add(&input, &mut findings, context, hygiene, assessment.show);
    retry_loops::add(&input, &mut findings, retries);
    model_mix::add(&input, &mut findings, model_mix);
    context_hygiene::add(&input, &mut findings, hygiene, &assessment);
    cache_expiry::add(&input, &mut findings, cache_expiry);
    delegation::add(&mut findings, delegation);
    stuck_session::add(&input, &mut findings, stuck);
    no_outcome::add(&input, &mut findings, no_outcome);
    skill_quality::add(&input, &mut findings);

    // Ranked by the USD saving, then by the weighted tokens, then in the order above; findings without
    // a saving last, in the order above (the sort is stable).
    findings.sort_by(|(a, wa), (b, wb)| {
        let has = |f: &Finding| {
            f.impact.saving.count > 0 || f.impact.saving_usd.is_some_and(|usd| usd > 0.0)
        };
        let (sa, sb) = (has(a), has(b));
        sb.cmp(&sa).then_with(|| {
            if !(sa && sb) {
                return std::cmp::Ordering::Equal;
            }
            let usd = match (a.impact.saving_usd, b.impact.saving_usd) {
                (Some(x), Some(y)) => y.total_cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            usd.then_with(|| wb.total_cmp(wa))
        })
    });
    let findings = findings
        .into_iter()
        .enumerate()
        .map(|(i, (mut f, _))| {
            f.rank = i as u32 + 1;
            f
        })
        .collect();

    AdviceReport {
        sessions: report.sessions,
        installed_skills: input.installed.len() as u32,
        baseline_total,
        total_tokens,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::Period;
    use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
    use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::model_mix::ModelMixUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::{
        close, find, priced, pricing, report, requests, skill,
    };
    use crate::analyzers::advice::types::{Confidence, FindingKind};
    use crate::analyzers::advice::{analyze, analyze_with};
    use crate::prices::PriceTable;

    #[test]
    fn nothing_to_say_gives_no_findings() {
        let r = analyze(&report(vec![skill("busy", true, 5, 0, (10, 300))]));
        assert!(r.findings.is_empty());
        assert_eq!(r.installed_skills, 1);
        assert_eq!(analyze(&SkillReport::default()).findings, []);
    }

    #[test]
    fn zero_tokens_give_no_share() {
        use crate::analyzers::skills::PeriodTotals;
        let mut r = report(vec![skill("idle", true, 0, 0, (10, 100))]);
        r.totals = PeriodTotals {
            requests: 1,
            ..PeriodTotals::default()
        };
        let a = analyze(&r);
        assert_eq!(
            find(&a, FindingKind::UnusedSkills).share_of_total_tokens,
            None
        );
        assert_eq!(
            find(&a, FindingKind::ContextSize).share_of_total_tokens,
            None
        );
    }

    #[test]
    fn listing_savings_are_their_totals_priced_as_cache_read() {
        let mut measured = skill("idle", true, 0, 0, (100, 4_000));
        measured.baseline.tokens = Tokens::measured(4_000);
        let a = priced(
            &report(vec![
                measured,
                skill("by-hand", true, 0, 2, (100, 2_000)),
                skill("long", true, 3, 0, (100, 13_200)), // 132 per request
            ]),
            &[],
            &ContextSaving::default(),
        );
        let unused = find(&a, FindingKind::UnusedSkills);
        assert_eq!(unused.impact.saving, Tokens::measured(4_000));
        assert_eq!(unused.impact.confidence, Confidence::Measured);
        // 4,000 × $0.50 / M
        assert!(close(unused.impact.saving_usd, 0.002));
        let by_hand = find(&a, FindingKind::ListedButLoadedByHand);
        assert_eq!(by_hand.impact.saving, Tokens::estimated(2_000));
        assert_eq!(by_hand.impact.confidence, Confidence::Estimated);
        assert!(close(by_hand.impact.saving_usd, 0.001));
        let costly = find(&a, FindingKind::CostlyDescriptions);
        // Per request: idle 40, by-hand 20, long 132. Only `long` is above the target:
        // (132 - 40) × 100 = 9,200.
        assert_eq!(costly.impact.saving, Tokens::estimated(9_200));
        assert_eq!(costly.impact.confidence, Confidence::Estimated);
        assert!(close(costly.impact.saving_usd, 0.0046));
    }

    #[test]
    fn a_large_context_saving_outranks_unused_skills_and_findings_without_saving_come_last() {
        let mut r = report(vec![
            skill("idle", true, 0, 0, (100, 4_000)),
            skill("gone", false, 2, 0, (0, 0)),
        ]);
        r.totals.requests = 100;
        let context = ContextSaving {
            cache_read: 1_000_000,
            requests: 5,
            usd: 0.1,
            priced_requests: 5,
            ..ContextSaving::default()
        };
        let a = priced(&r, &[], &context);
        let kinds: Vec<FindingKind> = a.findings.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            [
                FindingKind::ContextSize,
                FindingKind::UnusedSkills,
                FindingKind::UsedButNotInstalled
            ]
        );
        let ranks: Vec<u32> = a.findings.iter().map(|f| f.rank).collect();
        assert_eq!(ranks, [1, 2, 3]);
        let gone = find(&a, FindingKind::UsedButNotInstalled);
        assert_eq!(gone.impact.saving, Tokens::measured(0));
        assert_eq!(gone.impact.saving_usd, None);
    }

    #[test]
    fn without_prices_the_order_falls_back_to_weighted_tokens() {
        // Unused: 4,000 listing tokens × 0.1 = 400. Context: 1,000 input × 1 = 1,000. So context first,
        // although it has fewer tokens; and no finding has a USD saving.
        let mut r = report(vec![skill("idle", true, 0, 0, (100, 4_000))]);
        r.totals.requests = 10;
        let context = ContextSaving {
            input: 1_000,
            requests: 1,
            unpriced_requests: 1,
            ..ContextSaving::default()
        };
        let a = analyze_with(
            &r,
            &References::new(),
            &[],
            &context,
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::default(),
        );
        assert_eq!(a.findings[0].kind, FindingKind::ContextSize);
        assert_eq!(a.findings[1].kind, FindingKind::UnusedSkills);
        assert!(a.findings.iter().all(|f| f.impact.saving_usd.is_none()));
        // Cache write weighs 1.25: 900 cache write (1,125) beats 1,000 input.
        let write = ContextSaving {
            cache_write: 900,
            ..context
        };
        let mut unused = skill("idle", true, 0, 0, (100, 10_500)); // 1,050 weighted
        unused.baseline.tokens = Tokens::estimated(10_500);
        let mut r = report(vec![unused]);
        r.totals.requests = 10;
        let a = analyze_with(
            &r,
            &References::new(),
            &[],
            &write,
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::default(),
        );
        assert_eq!(a.findings[0].kind, FindingKind::ContextSize);
        let a = analyze_with(
            &r,
            &References::new(),
            &[],
            &ContextSaving {
                input: 1_000,
                ..ContextSaving::default()
            },
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::default(),
        );
        assert_eq!(
            a.findings[0].kind,
            FindingKind::UnusedSkills,
            "1,050 beats 1,000"
        );
    }

    #[test]
    fn pricing_averages_each_token_class_over_the_priced_requests() {
        let table = PriceTable::parse(
            r#"{
                "cheap": {"input": 1.0, "output": 5.0, "cache_write": 1.25, "cache_read": 0.1},
                "dear": {"input": 3.0, "output": 15.0, "cache_write": 3.75, "cache_read": 0.3}
            }"#,
        )
        .unwrap();
        let p = Pricing::from_sessions(
            &[requests(
                "s",
                &[
                    ("cheap", 1_000, 3_000, 0, false),
                    ("dear", 3_000, 1_000, 0, true),
                    ("unknown", 9_000, 9_000, 9_000, false),
                ],
            )],
            &Period::default(),
            &table,
        );
        assert_eq!((p.priced_requests, p.unpriced_requests), (2, 1));
        // Input: (1,000 × 1 + 3,000 × 3) / 4,000 = 2.5; cache read: (3,000 × 0.1 + 1,000 × 0.3) / 4,000.
        assert!((p.input - 2.5).abs() < 1e-9);
        assert!((p.cache_read - 0.15).abs() < 1e-9);
        // No cache write tokens: the plain average of the two prices.
        assert!((p.cache_write - 2.5).abs() < 1e-9);
        assert!(p.is_priced());

        let none = Pricing::from_sessions(
            &[requests("s", &[("unknown", 1, 1, 1, false)])],
            &Period::default(),
            &table,
        );
        assert!(!none.is_priced());
        assert_eq!(none.unpriced_requests, 1);
    }

    #[test]
    fn unpriced_requests_are_named_in_a_note() {
        let p = Pricing {
            unpriced_requests: 3,
            ..pricing()
        };
        let a = analyze_with(
            &report(vec![skill("idle", true, 0, 0, (10, 100))]),
            &References::new(),
            &[],
            &ContextSaving::default(),
            &RetryLoopUse::default(),
            &ModelMixUse::default(),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &p,
        );
        let f = find(&a, FindingKind::UnusedSkills);
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("3 requests without a price are left out")),
            "{:?}",
            f.notes
        );
        let quiet = priced(
            &report(vec![skill("idle", true, 0, 0, (10, 100))]),
            &[],
            &ContextSaving::default(),
        );
        assert!(
            find(&quiet, FindingKind::UnusedSkills)
                .notes
                .iter()
                .all(|n| !n.contains("without a price"))
        );
    }
}
