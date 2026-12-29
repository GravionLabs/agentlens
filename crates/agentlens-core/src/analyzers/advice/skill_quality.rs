//! Skill quality.

use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, share, times};
use crate::analyzers::advice::types::{Confidence, Finding, FindingKind, Impact, Item, Split};
use crate::analyzers::skills::SkillStats;
use crate::tokens::Tokens;

/// SkillQuality: a skill loaded twice into the same context (a repeat load) is listed from this many.
pub const MIN_REPEAT_LOADS: u32 = 1;

/// SkillQuality: misfires (a model load with no work after it) need at least this many ...
pub const MIN_MISFIRES: u32 = 2;

/// ... and this share of the skill's model loads (0.2 is 20 %).
pub const MIN_MISFIRE_SHARE: f64 = 0.2;

/// SkillQuality: a skill the user starts as `/name` at least this many times and the model never loads
/// is listed although the model could pick it (it sits in the listing for nothing).
pub const MIN_USER_ONLY_STARTS: u32 = 3;

/// SkillQuality: failing calls after a skill need at least this many ...
pub const MIN_FOLLOW_ON_ERRORS: u64 = 5;

/// ... at this many times the failure rate of the rest of the skill's sessions.
pub const MIN_ERROR_RATE_FACTOR: u64 = 2;

/// SkillQuality: retry loops that begin after a skill are listed from this many.
pub const MIN_FOLLOW_ON_RETRY_LOOPS: u32 = 1;

/// SkillQuality: compactions soon after a load need at least this many ...
pub const MIN_COMPACTIONS_SOON: u32 = 2;

/// ... and this share of the skill's loads (0.25 is 25 %).
pub const MIN_COMPACTION_SHARE: f64 = 0.25;

/// How the SkillQuality detail of an item names the signal of a skill only the user starts; `tips` finds
/// it by this text.
pub const USER_ONLY_SIGNAL: &str = "only started by /name";

/// The quality signals of a skill that pass their minimums, in the order of the table in the analyses
/// guide. The first three have a saving, the rest have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum QualitySignal {
    RepeatLoads,
    Misfires,
    UserOnly,
    Errors,
    RetryLoops,
    Compactions,
}

impl QualitySignal {
    pub(super) fn has_saving(self) -> bool {
        matches!(
            self,
            QualitySignal::RepeatLoads | QualitySignal::Misfires | QualitySignal::UserOnly
        )
    }
}

pub(super) fn quality_signals(s: &SkillStats) -> Vec<QualitySignal> {
    let q = &s.quality;
    let mut out = Vec::new();
    if q.repeat_loads >= MIN_REPEAT_LOADS {
        out.push(QualitySignal::RepeatLoads);
    }
    if q.misfires >= MIN_MISFIRES
        && f64::from(q.misfires) >= MIN_MISFIRE_SHARE * f64::from(s.triggers.model)
    {
        out.push(QualitySignal::Misfires);
    }
    if s.in_inventory && s.triggers.user >= MIN_USER_ONLY_STARTS && s.triggers.model == 0 {
        out.push(QualitySignal::UserOnly);
    }
    // Rates compared by cross-multiplying; a baseline without errors always passes.
    if q.follow_on_errors >= MIN_FOLLOW_ON_ERRORS
        && u128::from(q.follow_on_errors) * u128::from(q.baseline_calls)
            >= u128::from(MIN_ERROR_RATE_FACTOR)
                * u128::from(q.baseline_errors)
                * u128::from(q.follow_on_calls)
    {
        out.push(QualitySignal::Errors);
    }
    if q.follow_on_retry_loops >= MIN_FOLLOW_ON_RETRY_LOOPS {
        out.push(QualitySignal::RetryLoops);
    }
    if q.compactions_soon >= MIN_COMPACTIONS_SOON
        && f64::from(q.compactions_soon) >= MIN_COMPACTION_SHARE * f64::from(s.invocations)
    {
        out.push(QualitySignal::Compactions);
    }
    out
}

fn rate(errors: u64, calls: u64) -> String {
    format!("{:.0} %", share(errors, calls).unwrap_or(0.0) * 100.0)
}

/// The passing signals in words.
pub(super) fn quality_detail(s: &SkillStats, signals: &[QualitySignal]) -> String {
    let q = &s.quality;
    signals
        .iter()
        .map(|sig| match sig {
            QualitySignal::RepeatLoads => {
                format!(
                    "loaded again into the same context ({})",
                    times(q.repeat_loads)
                )
            }
            QualitySignal::Misfires => format!(
                "{} of {} model loads without any work after",
                q.misfires, s.triggers.model
            ),
            QualitySignal::UserOnly => {
                format!("{USER_ONLY_SIGNAL} ({})", times(s.triggers.user))
            }
            QualitySignal::Errors => format!(
                "{} failed calls after it vs {} in the rest of its sessions",
                rate(q.follow_on_errors, q.follow_on_calls),
                rate(q.baseline_errors, q.baseline_calls)
            ),
            QualitySignal::RetryLoops => format!(
                "{} after it",
                if q.follow_on_retry_loops == 1 {
                    "1 retry loop".to_owned()
                } else {
                    format!("{} retry loops", q.follow_on_retry_loops)
                }
            ),
            QualitySignal::Compactions => format!(
                "compaction soon after {} of {} loads",
                q.compactions_soon, s.invocations
            ),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The saving of one skill listed for SkillQuality: the loads that did no good, each priced as load
/// (cache write) and carry (the skill's own cache read : uncached ratio), and the listing of a skill
/// only the user starts (cache read).
pub(super) fn quality_split(s: &SkillStats, signals: &[QualitySignal]) -> Split {
    let mut split = Split::default();
    let wasted = u64::from(
        if signals.contains(&QualitySignal::RepeatLoads) {
            s.quality.repeat_loads
        } else {
            0
        } + if signals.contains(&QualitySignal::Misfires) {
            s.quality.misfires
        } else {
            0
        },
    );
    if wasted > 0 && s.invocations > 0 {
        let uses = f64::from(s.invocations);
        let load = s.load.count as f64 / uses * wasted as f64;
        // The carry is that of all loads in the context, also of those before the period.
        let carry = s.carry.tokens.count as f64 / s.loads_in_context() as f64 * wasted as f64;
        let carried = s.carry.cache_read_tokens + s.carry.uncached_tokens;
        let read_share = if carried > 0 {
            s.carry.cache_read_tokens as f64 / carried as f64
        } else {
            1.0
        };
        split.cache_write += load;
        split.cache_read += carry * read_share;
        split.input += carry * (1.0 - read_share);
    }
    if signals.contains(&QualitySignal::UserOnly) {
        split.cache_read += s.baseline.tokens.count as f64;
    }
    split
}

/// Skills with signs of a problem in the order of their events.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>) {
    let report = input.report;
    let total_tokens = input.total_tokens;
    let pricing = input.pricing;
    {
        struct Row<'a> {
            skill: &'a SkillStats,
            signals: Vec<QualitySignal>,
            split: Split,
            usd: Option<f64>,
            saving: u64,
        }
        let mut rows: Vec<Row> = report
            .skills
            .iter()
            .filter_map(|s| {
                let signals = quality_signals(s);
                if signals.is_empty() {
                    return None;
                }
                let split = quality_split(s, &signals);
                Some(Row {
                    skill: s,
                    usd: pricing.usd(&split),
                    saving: (split.input + split.cache_read + split.cache_write).round() as u64,
                    signals,
                    split,
                })
            })
            .collect();
        if !rows.is_empty() {
            let has = |r: &Row| r.signals.iter().any(|sig| sig.has_saving());
            rows.sort_by(|a, b| {
                has(b)
                    .cmp(&has(a))
                    .then_with(|| match (a.usd, b.usd) {
                        (Some(x), Some(y)) => y.total_cmp(&x),
                        _ => b.split.weight().total_cmp(&a.split.weight()),
                    })
                    .then_with(|| b.signals.len().cmp(&a.signals.len()))
                    .then_with(|| a.skill.name.cmp(&b.skill.name))
            });
            let items: Vec<Item> = rows
                .iter()
                .take(TOP)
                .map(|r| Item {
                    name: r.skill.name.clone(),
                    tokens: Tokens::estimated(r.saving),
                    requests: u64::from(r.skill.invocations),
                    detail: quality_detail(r.skill, &r.signals),
                    referenced_by: Vec::new(),
                    session_id: None,
                })
                .collect();
            let saved: u64 = rows.iter().map(|r| r.saving).sum();
            let split = rows.iter().fold(Split::default(), |mut acc, r| {
                acc.input += r.split.input;
                acc.cache_read += r.split.cache_read;
                acc.cache_write += r.split.cache_write;
                acc
            });
            let total = Tokens::estimated(saved);
            let mut f = finding(FindingKind::SkillQuality, rows.len(), items, Some(total));
            f.share_of_total_tokens = share(saved, total_tokens.count);
            if saved > 0 {
                f.impact = Impact {
                    saving: total,
                    saving_usd: pricing.usd(&split),
                    confidence: Confidence::Inferred,
                };
            }
            f.notes.push(
                "Signals count loads by the main agent only; skills of subagents are not judged. They hint at a problem and prove nothing.".to_owned(),
            );
            f.notes.push(
                "A skill can also appear in Costly descriptions or Large skill bodies; the savings of the findings are not additive.".to_owned(),
            );
            f.notes.push(
                "The saving is the load and carry of repeat loads and misfires, and the listing of a skill only started by /name. Errors, retry loops and compactions after a skill have no saving: their cost cannot be attributed to the skill; a skill listed only for them ranks last.".to_owned(),
            );
            input.unpriced_note(&mut f);
            findings.push((f, split.weight()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
    use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::model_mix::ModelMixUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::skill;
    use crate::analyzers::advice::test_support::{close, find, pricing, report};
    use crate::analyzers::advice::{analyze, analyze_with};
    use crate::analyzers::skills::CarryCost;
    use crate::analyzers::skills::TriggerCounts;
    use crate::references::References;

    /// A quality skill: loaded four times, two by the model, two by the user, with the given tweak.
    fn quality_skill(name: &str, tweak: impl FnOnce(&mut SkillStats)) -> SkillStats {
        let mut s = skill(name, true, 4, 0, (100, 1000));
        s.triggers = TriggerCounts {
            model: 2,
            user: 2,
            nested: 0,
        };
        tweak(&mut s);
        s
    }

    /// The names listed for SkillQuality, or none when the finding is missing.
    fn quality_names(skills: Vec<SkillStats>) -> Vec<String> {
        analyze(&report(skills))
            .findings
            .iter()
            .find(|f| f.kind == FindingKind::SkillQuality)
            .map(|f| f.items.iter().map(|i| i.name.clone()).collect())
            .unwrap_or_default()
    }

    fn listed(tweak: impl FnOnce(&mut SkillStats)) -> bool {
        !quality_names(vec![quality_skill("s", tweak)]).is_empty()
    }

    #[test]
    fn a_repeat_load_passes_at_one_and_none_is_no_finding() {
        assert!(listed(|s| s.quality.repeat_loads = 1));
        assert!(!listed(|s| s.quality.repeat_loads = 0));
    }

    #[test]
    fn misfires_need_two_and_a_fifth_of_the_model_loads() {
        // 2 of 10 model loads: at the minimum of both.
        assert!(listed(|s| {
            s.triggers.model = 10;
            s.quality.misfires = 2;
        }));
        // 2 of 11: just below 20 %.
        assert!(!listed(|s| {
            s.triggers.model = 11;
            s.quality.misfires = 2;
        }));
        // 1 of 2 is 50 % but a single misfire is below the count.
        assert!(!listed(|s| {
            s.triggers.model = 2;
            s.quality.misfires = 1;
        }));
    }

    #[test]
    fn a_skill_only_the_user_starts_needs_three_starts_no_model_load_and_an_installed_skill() {
        let only = |user: u32, model: u32, installed: bool| {
            listed(|s| {
                s.triggers.user = user;
                s.triggers.model = model;
                s.in_inventory = installed;
            })
        };
        assert!(only(3, 0, true));
        assert!(!only(2, 0, true));
        assert!(!only(3, 1, true));
        assert!(!only(3, 0, false));
    }

    #[test]
    fn errors_after_a_skill_need_five_at_twice_the_rate_of_the_rest() {
        let errors = |fe: u64, fc: u64, be: u64, bc: u64| {
            listed(|s| {
                s.quality.follow_on_errors = fe;
                s.quality.follow_on_calls = fc;
                s.quality.baseline_errors = be;
                s.quality.baseline_calls = bc;
            })
        };
        // 20 % against 10 %: exactly twice.
        assert!(errors(5, 25, 10, 100));
        // 20 % against 10.1 %: just below.
        assert!(!errors(5, 25, 101, 1000));
        // Twice the rate but only 4 errors.
        assert!(!errors(4, 10, 1, 100));
        // A baseline without errors: five errors pass, four do not.
        assert!(errors(5, 100, 0, 200));
        assert!(!errors(4, 100, 0, 200));
        // No baseline calls at all counts as no errors.
        assert!(errors(5, 100, 0, 0));
    }

    #[test]
    fn a_retry_loop_after_a_skill_passes_at_one() {
        assert!(listed(|s| s.quality.follow_on_retry_loops = 1));
        assert!(!listed(|s| s.quality.follow_on_retry_loops = 0));
    }

    #[test]
    fn compactions_soon_after_need_two_and_a_quarter_of_the_loads() {
        // 2 of 8 loads is exactly 25 %.
        assert!(listed(|s| {
            s.invocations = 8;
            s.quality.compactions_soon = 2;
        }));
        // 2 of 9 is below.
        assert!(!listed(|s| {
            s.invocations = 9;
            s.quality.compactions_soon = 2;
        }));
        // 1 of 1 is 100 % but below the count.
        assert!(!listed(|s| {
            s.invocations = 1;
            s.quality.compactions_soon = 1;
        }));
    }

    #[test]
    fn no_skill_passing_no_finding() {
        assert!(quality_names(vec![quality_skill("calm", |_| {})]).is_empty());
    }

    #[test]
    fn the_saving_is_the_wasted_loads_times_load_and_carry_per_use() {
        let mut s = quality_skill("heavy", |s| {
            s.quality.repeat_loads = 1;
            s.triggers.model = 4;
            s.quality.misfires = 2;
            s.load = Tokens::estimated(400);
            s.carry = CarryCost {
                requests: 40,
                tokens: Tokens::estimated(2000),
                cache_read_tokens: 1500,
                uncached_tokens: 500,
            };
        });
        s.triggers.user = 0;
        let r = report(vec![s]);
        let a = analyze_with(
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
            &StuckUse::default(),
            &pricing(),
        );
        let f = find(&a, FindingKind::SkillQuality);
        // 3 wasted loads x (100 load + 500 carry) = 1800 tokens.
        assert_eq!(f.impact.saving.count, 1800);
        assert_eq!(f.impact.confidence, Confidence::Inferred);
        // 300 cache write at 3.75, 1125 cache read at 0.5, 375 input at 3.
        assert!(close(f.impact.saving_usd, 2812.5 / 1_000_000.0));
        assert_eq!(f.items[0].tokens.count, 1800);
        assert_eq!(
            f.items[0].detail,
            "loaded again into the same context (once); 2 of 4 model loads without any work after"
        );
    }

    #[test]
    fn a_skill_only_the_user_starts_saves_its_listing_as_cache_read() {
        let a = analyze(&report(vec![quality_skill("manual", |s| {
            s.triggers.user = 5;
            s.triggers.model = 0;
        })]));
        let f = find(&a, FindingKind::SkillQuality);
        assert_eq!(f.impact.saving.count, 1000);
        assert_eq!(f.items[0].detail, "only started by /name (5 times)");
    }

    #[test]
    fn signals_without_a_saving_rank_after_skills_with_one_and_have_no_saving() {
        let a = analyze(&report(vec![
            quality_skill("a-loops", |s| s.quality.follow_on_retry_loops = 3),
            quality_skill("z-repeat", |s| {
                s.quality.repeat_loads = 1;
                s.load = Tokens::estimated(40);
            }),
        ]));
        let f = find(&a, FindingKind::SkillQuality);
        let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["z-repeat", "a-loops"]);
        assert_eq!(f.items[1].tokens.count, 0);
        assert_eq!(f.items[1].detail, "3 retry loops after it");
        assert_eq!(f.count, 2);
        assert_eq!(f.impact.saving.count, 10);
    }

    #[test]
    fn a_skill_only_with_signals_without_saving_leaves_the_finding_without_impact() {
        let a = analyze(&report(vec![quality_skill("loops", |s| {
            s.quality.follow_on_retry_loops = 1;
        })]));
        let f = find(&a, FindingKind::SkillQuality);
        assert_eq!(f.impact.saving.count, 0);
        assert_eq!(f.impact.saving_usd, None);
    }

    #[test]
    fn the_error_detail_compares_both_rates() {
        let a = analyze(&report(vec![quality_skill("e", |s| {
            s.quality.follow_on_errors = 5;
            s.quality.follow_on_calls = 25;
            s.quality.baseline_errors = 10;
            s.quality.baseline_calls = 100;
        })]));
        assert_eq!(
            find(&a, FindingKind::SkillQuality).items[0].detail,
            "20 % failed calls after it vs 10 % in the rest of its sessions"
        );
    }

    #[test]
    fn ties_in_saving_go_by_signal_count_then_name() {
        let a = analyze(&report(vec![
            quality_skill("b", |s| s.quality.follow_on_retry_loops = 1),
            quality_skill("a", |s| s.quality.follow_on_retry_loops = 1),
            quality_skill("c", |s| {
                s.quality.follow_on_retry_loops = 1;
                s.quality.follow_on_errors = 5;
            }),
        ]));
        let names: Vec<&str> = find(&a, FindingKind::SkillQuality)
            .items
            .iter()
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(names, ["c", "a", "b"]);
    }

    #[test]
    fn the_carry_of_a_wasted_load_is_averaged_over_all_loads_in_the_context() {
        // 1 of 2 loads of the period is wasted; 2 earlier loads are part of the carry.
        let mut s = skill("s", true, 2, 0, (0, 0));
        s.load = Tokens::measured(2_000);
        s.quality.repeat_loads = 1;
        s.earlier_loads.count = 2;
        s.carry = CarryCost {
            requests: 40,
            tokens: Tokens::estimated(40_000),
            cache_read_tokens: 40_000,
            uncached_tokens: 0,
        };
        let split = quality_split(&s, &quality_signals(&s));
        assert_eq!((split.cache_write, split.cache_read), (1_000.0, 10_000.0));
    }
}
