//! The pages that list what the command line has, checked against it.

use std::collections::BTreeSet;

use crate::process::agentlens;

const COMPATIBILITY: &str = include_str!("../../../../docs/guide/compatibility.md");
const ANALYSES: &str = include_str!("../../../../docs/guide/analyses.md");
const README: &str = include_str!("../../../../README.md");
const GUIDE: &str = include_str!("../../../../docs/guide/README.md");

/// The subcommands `agentlens --help` lists, without clap's own `help`.
fn commands() -> BTreeSet<String> {
    let home = tempfile::tempdir().unwrap();
    let out = agentlens(home.path()).arg("--help").output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        // A command is indented by two spaces; a wrapped description by more.
        .filter_map(|line| line.strip_prefix("  ").filter(|l| !l.starts_with(' ')))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_string)
        .collect()
}

/// The names of the analyses page, as its `##` headings give them.
fn analyses() -> Vec<String> {
    ANALYSES
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .map(str::to_lowercase)
        .collect()
}

#[test]
fn the_compatibility_page_names_every_command() {
    let row = COMPATIBILITY
        .lines()
        .find(|line| line.starts_with("| **Commands and flags**"))
        .expect("the row of the commands");
    let (_, list) = row.split_once("the commands (").expect("the list");
    let (list, _) = list.split_once(')').expect("the end of the list");
    let named: BTreeSet<String> = list
        .split(", ")
        .map(|name| name.trim_matches('`').to_string())
        .collect();
    let commands = commands();
    assert!(commands.contains("scan"), "{commands:?}");
    assert_eq!(named, commands);
}

#[test]
fn the_readme_names_the_analyses_of_the_page() {
    let row = README
        .lines()
        .find(|line| line.starts_with("| [The analyses]"))
        .expect("the row of the analyses page");
    let about = row.split('|').nth(2).expect("the second column").trim();
    let named: Vec<&str> = about.split(", ").collect();
    assert_eq!(named, analyses());
}

#[test]
fn the_guide_list_names_the_analyses_of_the_page() {
    let line = GUIDE
        .lines()
        .find(|line| line.contains("[The analyses](analyses.md)"))
        .expect("the entry of the analyses page");
    let (_, about) = line.split_once("): ").expect("the description");
    let about = about.trim_end_matches('.').replace(" and ", ", ");
    let named: Vec<&str> = about.split(", ").collect();
    assert_eq!(named, analyses());
}
