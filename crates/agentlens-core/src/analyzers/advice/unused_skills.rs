//! Unused skills, and skills that are only read through their files.

use crate::analyzers::advice::common::{TOP, finding, n, share, sum, times};
use crate::analyzers::advice::costly_descriptions::per_request;
use crate::analyzers::advice::types::{Finding, FindingKind, Item};
use crate::analyzers::advice::{Inputs, confidence_of, estimate_note};
use crate::analyzers::skills::SkillStats;
use crate::references::{Reference, References};
use crate::tokens::Tokens;

/// Installed skills nobody used, neither by loading nor through their files, and that no request still
/// carried from a load before the period.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>, references: &References) {
    let installed = &input.installed;
    let baseline_total = input.baseline_total;
    let total_tokens = input.total_tokens;
    let listing_note = &input.listing_note;
    let mut unused: Vec<&SkillStats> = installed
        .iter()
        .copied()
        .filter(|s| s.is_unused())
        .collect();
    let referenced = |s: &SkillStats| references.get(&s.name).is_some_and(|r| !r.is_empty());
    unused.sort_by(|a, b| {
        referenced(a)
            .cmp(&referenced(b))
            .then_with(|| b.baseline.tokens.count.cmp(&a.baseline.tokens.count))
            .then_with(|| a.name.cmp(&b.name))
    });
    if !unused.is_empty() {
        let items: Vec<Item> = unused
            .iter()
            .map(|s| Item {
                name: s.name.clone(),
                tokens: s.baseline.tokens,
                requests: s.baseline.requests,
                detail: {
                    let mut detail = format!(
                        "{} tokens in {} requests",
                        n(s.baseline.tokens.count),
                        n(s.baseline.requests)
                    );
                    if let Some(refs) = references.get(&s.name).filter(|r| !r.is_empty()) {
                        let labels: Vec<String> = refs.iter().map(Reference::label).collect();
                        detail.push_str(&format!("; referenced by {}", labels.join(", ")));
                    }
                    detail
                },
                referenced_by: references.get(&s.name).cloned().unwrap_or_default(),
                session_id: None,
            })
            .collect();
        let total = sum(&items);
        let mut f = finding(FindingKind::UnusedSkills, items.len(), items, Some(total));
        f.share_of_baseline = share(total.count, baseline_total.count);
        f.share_of_total_tokens = share(total.count, total_tokens.count);
        if !total.measured {
            f.notes.push(estimate_note());
        }
        f.notes.push(
            "A skill that is only needed now and then, or by a tool outside the sessions that were read, can still be worth keeping.".to_owned(),
        );
        f.notes.extend(listing_note.clone());
        if unused.iter().any(|s| referenced(s)) {
            f.notes.push(
                "Skills that an installed agent, command or skill names are listed last. A mention in a file does not prove that the skill is used, only that something is meant to use it.".to_owned(),
            );
        }
        let (impact, weight) = input.listing_impact(total, confidence_of(total));
        f.impact = impact;
        input.unpriced_note(&mut f);
        findings.push((f, weight));
    }
}

/// Installed skills that are read through their files but never loaded.
pub(super) fn add_loaded_by_hand(input: &Inputs, findings: &mut Vec<(Finding, f64)>) {
    let installed = &input.installed;
    let baseline_total = input.baseline_total;
    let total_tokens = input.total_tokens;
    let mut by_hand: Vec<&SkillStats> = installed
        .iter()
        .copied()
        .filter(|s| s.loads_in_context() == 0 && s.file_uses > 0)
        .collect();
    by_hand.sort_by(|a, b| {
        b.baseline
            .tokens
            .count
            .cmp(&a.baseline.tokens.count)
            .then_with(|| a.name.cmp(&b.name))
    });
    if !by_hand.is_empty() {
        let items: Vec<Item> = by_hand
            .iter()
            .take(TOP)
            .map(|s| Item {
                name: s.name.clone(),
                tokens: s.baseline.tokens,
                requests: s.baseline.requests,
                detail: format!(
                    "{} tokens per request, {} in total; files used {}",
                    n(per_request(s)),
                    n(s.baseline.tokens.count),
                    times(s.file_uses)
                ),
                referenced_by: Vec::new(),
                session_id: None,
            })
            .collect();
        let total = Tokens {
            count: by_hand.iter().map(|s| s.baseline.tokens.count).sum(),
            measured: by_hand.iter().all(|s| s.baseline.tokens.measured),
        };
        let mut f = finding(
            FindingKind::ListedButLoadedByHand,
            by_hand.len(),
            items,
            Some(total),
        );
        f.share_of_baseline = share(total.count, baseline_total.count);
        f.share_of_total_tokens = share(total.count, total_tokens.count);
        if !total.measured {
            f.notes.push(estimate_note());
        }
        f.notes.push(
            "That the files were read on instruction of another skill is inferred: a file use does not prove who asked for it, and a skill that is also useful on its own can stay listed.".to_owned(),
        );
        let (impact, weight) = input.listing_impact(total, confidence_of(total));
        f.impact = impact;
        input.unpriced_note(&mut f);
        findings.push((f, weight));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze;
    use crate::analyzers::advice::test_support::{find, report, skill, with};

    #[test]
    fn unused_skills_are_those_neither_loaded_nor_used_through_files() {
        let r = analyze(&report(vec![
            skill("loaded", true, 2, 0, (100, 1000)),
            skill("by-files", true, 0, 3, (100, 1000)),
            skill("idle-big", true, 0, 0, (100, 3000)),
            skill("idle-small", true, 0, 0, (100, 1000)),
        ]));
        let f = find(&r, FindingKind::UnusedSkills);
        let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["idle-big", "idle-small"], "largest cost first");
        assert_eq!(f.count, 2);
        assert_eq!(f.total, Some(Tokens::estimated(4000)));
        // The baseline of all four skills is 6000 tokens; the two idle ones are two thirds of it.
        assert_eq!(r.baseline_total, Tokens::estimated(6000));
        assert!((f.share_of_baseline.unwrap() - 4000.0 / 6000.0).abs() < 1e-9);
        assert!(
            f.notes.iter().any(|n| n.contains("estimates")),
            "an estimate says so"
        );
    }

    #[test]
    fn a_sum_of_measured_listings_is_measured() {
        let mut a = skill("a", true, 0, 0, (10, 100));
        a.baseline.tokens = Tokens::measured(100);
        let r = analyze(&report(vec![a]));
        let f = find(&r, FindingKind::UnusedSkills);
        assert_eq!(f.total, Some(Tokens::measured(100)));
        assert!(!f.notes.iter().any(|n| n.contains("estimates")));
        assert!(r.baseline_total.measured);
    }

    #[test]
    fn skills_that_are_only_used_through_their_files_have_their_own_finding() {
        let by_hand = {
            let mut s = skill("stack", true, 0, 3, (10, 2_000));
            s.baseline.tokens = Tokens::estimated(2_000);
            s
        };
        let a = analyze(&report(vec![
            by_hand,
            skill("idle", true, 0, 0, (10, 500)),
            skill("loaded", true, 2, 4, (10, 800)),
            skill("gone", false, 0, 2, (10, 900)),
        ]));
        let f = find(&a, FindingKind::ListedButLoadedByHand);
        assert_eq!(f.count, 1);
        assert_eq!(f.items[0].name, "stack");
        assert_eq!(f.items[0].requests, 10);
        assert!(f.items[0].detail.contains("files used 3 times"));
        assert_eq!(f.total, Some(Tokens::estimated(2_000)));
        assert!(f.notes.iter().any(|n| n.contains("inferred")));
        // `unused` keeps only skills with neither loads nor file uses.
        let unused = find(&a, FindingKind::UnusedSkills);
        assert_eq!(unused.count, 1);
        assert_eq!(unused.items[0].name, "idle");
    }

    #[test]
    fn no_file_only_skill_no_finding() {
        let a = analyze(&report(vec![skill("loaded", true, 2, 4, (10, 800))]));
        assert!(
            a.findings
                .iter()
                .all(|f| f.kind != FindingKind::ListedButLoadedByHand)
        );
    }

    #[test]
    fn file_only_skills_are_sorted_cut_and_measured_only_if_all_are() {
        let mut skills: Vec<SkillStats> = (0..12)
            .map(|i| {
                let mut s = skill(&format!("s{i:02}"), true, 0, 1, (10, 100 + i));
                s.baseline.tokens = Tokens::measured(100 + i);
                s
            })
            .collect();
        skills.push(skill("tie-b", true, 0, 1, (10, 111)));
        skills.push(skill("tie-a", true, 0, 1, (10, 111)));
        let mut r = report(skills.clone());
        r.totals.tokens = 1_000_000;
        let f = find(&analyze(&r), FindingKind::ListedButLoadedByHand).clone();
        assert_eq!(f.count, 14);
        assert_eq!(f.items.len(), TOP);
        let names: Vec<&str> = f.items.iter().take(4).map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            ["s11", "tie-a", "tie-b", "s10"],
            "most tokens first, equal tokens by name"
        );
        assert!(!f.total.unwrap().measured, "the tie skills are estimated");
        assert_eq!(f.total.unwrap().count, (100..112).sum::<u64>() + 222);
        assert!(f.share_of_total_tokens.is_some());

        skills.truncate(12);
        let f = find(
            &analyze(&report(skills)),
            FindingKind::ListedButLoadedByHand,
        )
        .clone();
        assert!(f.total.unwrap().measured);
    }

    #[test]
    fn unused_skills_that_something_names_are_marked_and_ranked_last() {
        use crate::references::ReferenceKind;
        let mut refs = References::new();
        refs.insert(
            "big".into(),
            vec![Reference {
                kind: ReferenceKind::Agent,
                name: "flow".into(),
            }],
        );
        let r = report(vec![
            skill("big", true, 0, 0, (10, 9_000)),
            skill("small", true, 0, 0, (10, 100)),
            skill("mid", true, 0, 0, (10, 500)),
        ]);
        let a = with(&r, &refs, &[]);
        let f = find(&a, FindingKind::UnusedSkills);
        let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            ["mid", "small", "big"],
            "referenced skills come last"
        );
        assert_eq!(f.items[2].referenced_by.len(), 1);
        assert!(f.items[2].detail.contains("referenced by agent flow"));
        assert!(f.items[0].referenced_by.is_empty());
        assert!(!f.items[0].detail.contains("referenced"));
        assert!(f.notes.iter().any(|n| n.contains("does not prove")));
        // Without references nothing changes.
        let plain = analyze(&r);
        let f = find(&plain, FindingKind::UnusedSkills);
        assert_eq!(f.items[0].name, "big");
        assert!(f.notes.iter().all(|n| !n.contains("does not prove")));
    }

    #[test]
    fn the_client_listing_is_compared_with_the_computed_baseline() {
        use crate::analyzers::skills::PeriodTotals;
        let mut r = report(vec![skill("idle", true, 0, 0, (100, 20_000))]);
        r.totals = PeriodTotals {
            requests: 100,
            listing_sessions: 2,
            listing_tokens: Tokens::estimated(12_000),
            ..PeriodTotals::default()
        };
        let a = analyze(&r);
        for kind in [FindingKind::UnusedSkills, FindingKind::CostlyDescriptions] {
            let note = find(&a, kind)
                .notes
                .iter()
                .find(|n| n.contains("skill listings"))
                .unwrap_or_else(|| panic!("{kind:?} has no listing note"));
            assert!(note.contains("~6,000 tokens per session"), "{note}");
            assert!(note.contains("(2 sessions)"), "{note}");
            assert!(
                note.contains("1 installed skills AgentLens found cost 200 tokens per request"),
                "{note}"
            );
        }
        // Reported by the client: no tilde; no listing: no note.
        r.totals.listing_tokens.measured = true;
        let a = analyze(&r);
        let notes = &find(&a, FindingKind::UnusedSkills).notes;
        assert!(notes.iter().any(|n| n.contains("listings of 6,000 tokens")));
        r.totals.listing_sessions = 0;
        assert!(
            find(&analyze(&r), FindingKind::UnusedSkills)
                .notes
                .iter()
                .all(|n| !n.contains("skill listings"))
        );
    }
}
