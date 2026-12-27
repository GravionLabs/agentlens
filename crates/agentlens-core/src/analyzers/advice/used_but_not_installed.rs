//! Skills used but not installed.

use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{finding, times};
use crate::analyzers::advice::types::{Finding, FindingKind, Item};
use crate::analyzers::skills::SkillStats;

/// Loaded but no longer installed.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>) {
    let report = input.report;
    let mut gone: Vec<&SkillStats> = report
        .skills
        .iter()
        .filter(|s| !s.in_inventory && s.invocations > 0)
        .collect();
    gone.sort_by(|a, b| {
        b.invocations
            .cmp(&a.invocations)
            .then_with(|| a.name.cmp(&b.name))
    });
    if !gone.is_empty() {
        let items: Vec<Item> = gone
            .iter()
            .map(|s| Item {
                name: s.name.clone(),
                tokens: s.load,
                requests: u64::from(s.invocations),
                detail: format!("loaded {}", times(s.invocations)),
                referenced_by: Vec::new(),
                session_id: None,
            })
            .collect();
        let mut f = finding(FindingKind::UsedButNotInstalled, items.len(), items, None);
        f.notes.push(
            "Skills built into the client or supplied by a plugin are not in the folders AgentLens inventories and show up here too.".to_owned(),
        );
        findings.push((f, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze;
    use crate::analyzers::advice::test_support::{find, report, skill};

    #[test]
    fn skills_used_but_not_installed_are_listed_by_how_often_they_were_loaded() {
        let r = analyze(&report(vec![
            skill("gone", false, 3, 0, (0, 0)),
            skill("also-gone", false, 1, 0, (0, 0)),
            skill("never-seen", false, 0, 0, (0, 0)),
            skill("here", true, 1, 0, (10, 100)),
        ]));
        let f = find(&r, FindingKind::UsedButNotInstalled);
        let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["gone", "also-gone"]);
        assert_eq!(f.items[0].requests, 3);
    }
}
