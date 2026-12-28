//! Large skill bodies.

use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, share, times};
use crate::analyzers::advice::types::{Confidence, Finding, FindingKind, Impact, Item, Split};
use crate::analyzers::skills::SkillStats;
use crate::tokens::Tokens;

/// A skill body of about this many tokens holds what the model has to decide; what is above it is
/// what moving deterministic steps into a script could save (the saving of Large skill bodies).
pub const BODY_TARGET_TOKENS: u64 = 2_000;

/// Loaded bodies that stay in the context.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>) {
    let report = input.report;
    let total_tokens = input.total_tokens;
    let pricing = input.pricing;
    let mut bodies: Vec<&SkillStats> = report
        .skills
        .iter()
        .filter(|s| s.carry.tokens.count > 0)
        .collect();
    bodies.sort_by(|a, b| {
        b.carry
            .tokens
            .count
            .cmp(&a.carry.tokens.count)
            .then_with(|| a.name.cmp(&b.name))
    });
    if !bodies.is_empty() {
        let items = bodies
            .iter()
            .take(TOP)
            .map(|s| Item {
                name: s.name.clone(),
                tokens: s.carry.tokens,
                requests: s.carry.requests,
                detail: if s.invocations == 0 {
                    format!(
                        "loaded before the period, sent again in {} requests",
                        n(s.carry.requests)
                    )
                } else {
                    format!(
                        "{} tokens loaded {}, sent again in {} requests",
                        n(s.load.count),
                        times(s.invocations),
                        n(s.carry.requests)
                    )
                },
                referenced_by: Vec::new(),
                session_id: None,
            })
            .collect();
        let carry_total = Tokens::estimated(bodies.iter().map(|s| s.carry.tokens.count).sum());
        let mut f = finding(
            FindingKind::LargeBodies,
            bodies.len(),
            items,
            Some(carry_total),
        );
        f.share_of_total_tokens = share(carry_total.count, total_tokens.count);
        f.notes.push(
            "Carry is an estimate: the body size times the requests after it; most of it is served from the cache, which is cheap.".to_owned(),
        );
        // The body above the target, times the requests that carried it, split like the skill's carry.
        let mut split = Split::default();
        let mut saved = 0;
        for s in &bodies {
            let per_load = s
                .tokens_in_context()
                .checked_div(s.loads_in_context())
                .unwrap_or(0);
            let tokens = per_load.saturating_sub(BODY_TARGET_TOKENS) * s.carry.requests;
            saved += tokens;
            let carried = s.carry.cache_read_tokens + s.carry.uncached_tokens;
            let read_share = if carried > 0 {
                s.carry.cache_read_tokens as f64 / carried as f64
            } else {
                1.0
            };
            split.cache_read += tokens as f64 * read_share;
            split.input += tokens as f64 * (1.0 - read_share);
        }
        f.impact = Impact {
            saving: Tokens::estimated(saved),
            saving_usd: pricing.usd(&split),
            confidence: Confidence::Estimated,
        };
        f.notes.push(format!(
            "The saving is the part of each body above {} tokens, times the requests that carried it.",
            n(BODY_TARGET_TOKENS)
        ));
        input.unpriced_note(&mut f);
        findings.push((f, split.weight()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::test_support::{close, find, priced, report, skill};
    use crate::analyzers::skills::CarryCost;

    #[test]
    fn large_bodies_save_the_body_above_the_target_times_its_requests() {
        // 10,000 tokens in 2 loads = 5,000 per load; (5,000 - 2,000) × 40 requests = 120,000.
        let mut big = skill("big", true, 2, 0, (10, 100));
        big.load = Tokens::measured(10_000);
        big.carry = CarryCost {
            requests: 40,
            tokens: Tokens::estimated(200_000),
            cache_read_tokens: 150_000,
            uncached_tokens: 50_000,
        };
        // 1,500 per load is below the target: nothing to save.
        let mut small = skill("small", true, 1, 0, (10, 100));
        small.load = Tokens::measured(1_500);
        small.carry = CarryCost {
            requests: 30,
            tokens: Tokens::estimated(45_000),
            cache_read_tokens: 45_000,
            uncached_tokens: 0,
        };
        let a = priced(&report(vec![big, small]), &[], &ContextSaving::default());
        let f = find(&a, FindingKind::LargeBodies);
        assert_eq!(f.impact.saving, Tokens::estimated(120_000));
        assert_eq!(f.impact.confidence, Confidence::Estimated);
        // 75% of the carry was cache read: 90,000 × $0.50 + 30,000 × $3 per M = $0.135.
        assert!(close(f.impact.saving_usd, 0.135), "{:?}", f.impact);
        assert!(f.notes.iter().any(|n| n.contains("above 2,000 tokens")));
    }

    #[test]
    fn a_body_loaded_before_the_period_is_listed_with_its_own_size() {
        let mut s = skill("early", true, 0, 0, (10, 100));
        s.earlier_loads = crate::analyzers::skills::EarlierLoads {
            count: 1,
            tokens: 5_000,
        };
        s.carry = CarryCost {
            requests: 10,
            tokens: Tokens::estimated(50_000),
            cache_read_tokens: 50_000,
            uncached_tokens: 0,
        };
        let a = priced(&report(vec![s]), &[], &ContextSaving::default());
        let f = find(&a, FindingKind::LargeBodies);
        // (5,000 - 2,000) × 10 requests.
        assert_eq!(f.impact.saving, Tokens::estimated(30_000));
        assert_eq!(
            f.items[0].detail,
            "loaded before the period, sent again in 10 requests"
        );
        assert!(
            a.findings
                .iter()
                .all(|f| f.kind != FindingKind::UnusedSkills),
            "a skill that is still carried is not unused"
        );
    }
}
