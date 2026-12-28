//! `--tz`: what a date is and which day a use belongs to. The skill uses of the fixtures are at
//! 2026-10-01 11:00 UTC, which is already 2026-10-02 in Kiritimati (UTC+14).

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use tempfile::TempDir;

const AHEAD: &str = "Pacific/Kiritimati";

fn home() -> TempDir {
    let fixtures = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../agentlens-core/tests/fixtures/claude_code"
    ));
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in ["skills.jsonl", "basic.jsonl"] {
        fs::copy(fixtures.join(f), projects.join(f)).unwrap();
    }
    dir
}

fn agentlens(home: &TempDir, args: &[&str]) -> Command {
    let mut cmd = crate::process::agentlens(home.path());
    cmd.args(args);
    cmd
}

fn stdout(cmd: &mut Command) -> String {
    let out = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(out).unwrap()
}

fn skills(home: &TempDir, args: &[&str]) -> Value {
    let mut cmd = agentlens(home, &["skills", "--format", "json"]);
    serde_json::from_str(&stdout(cmd.args(args))).unwrap()
}

fn days(report: &Value) -> Vec<String> {
    report["skills"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["uses_by_day"].as_object().unwrap().keys().cloned())
        .collect()
}

#[test]
fn uses_by_day_counts_the_days_of_the_zone() {
    let home = home();
    let utc = days(&skills(&home, &["--tz", "UTC"]));
    assert!(
        !utc.is_empty() && utc.iter().all(|d| d == "2026-10-01"),
        "{utc:?}"
    );
    let ahead = days(&skills(&home, &["--tz", AHEAD]));
    assert!(ahead.iter().all(|d| d == "2026-10-02"), "{ahead:?}");
    assert_eq!(ahead.len(), utc.len());
}

#[test]
fn the_zone_of_the_system_is_the_default() {
    let home = home();
    let mut cmd = agentlens(&home, &["skills", "--format", "json"]);
    let report = serde_json::from_str(&stdout(cmd.env("TZ", AHEAD))).unwrap();
    assert!(days(&report).iter().all(|d| d == "2026-10-02"));
}

#[test]
fn a_date_is_midnight_of_the_zone_and_an_instant_is_not_moved() {
    let home = home();
    let sessions = |args: &[&str]| skills(&home, args)["sessions"].as_u64().unwrap();
    assert_eq!(sessions(&["--tz", "UTC", "--since", "2026-10-02"]), 0);
    assert_eq!(sessions(&["--tz", AHEAD, "--since", "2026-10-02"]), 2);
    assert_eq!(sessions(&["--tz", AHEAD, "--until", "2026-10-02"]), 0);
    assert_eq!(
        sessions(&["--tz", AHEAD, "--since", "2026-10-02T00:00:00Z"]),
        0
    );
}

#[test]
fn an_unknown_zone_is_an_error_naming_the_flag() {
    let home = home();
    agentlens(&home, &["skills", "--tz", "Mars/Olympus"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "--tz: unknown time zone `Mars/Olympus`",
        ));
}

#[test]
fn an_unreadable_system_zone_is_utc_and_said_once() {
    let home = home();
    for command in ["skills", "trend", "tips"] {
        let mut cmd = agentlens(&home, &[command]);
        let out = cmd.env("TZ", "Nowhere/Nothing").assert().success();
        let err = String::from_utf8(out.get_output().stderr.clone()).unwrap();
        let said = err.matches("cannot read the time zone of the system: UTC is used");
        assert_eq!(said.count(), 1, "{command}: {err}");
    }
    let mut cmd = agentlens(&home, &["skills", "--format", "json"]);
    let report = serde_json::from_str(&stdout(cmd.env("TZ", "Nowhere/Nothing"))).unwrap();
    assert!(days(&report).iter().all(|d| d == "2026-10-01"));
}

#[test]
fn times_and_days_shown_without_an_offset_are_of_the_zone() {
    let home = home();
    let table = stdout(&mut agentlens(
        &home,
        &["cost", "--by", "session", "--tz", AHEAD],
    ));
    assert!(table.contains("2026-10-02 01:"), "{table}");
    let trend = stdout(&mut agentlens(
        &home,
        &[
            "trend",
            "--tz",
            AHEAD,
            "--since",
            "2026-10-02",
            "--until",
            "2026-10-03",
        ],
    ));
    assert!(trend.contains("period 2026-10-02..2026-10-03"), "{trend}");
}

#[test]
fn the_html_report_names_its_zone() {
    let home = home();
    let file = home.path().join("report.html");
    let file_arg = file.to_str().unwrap();
    agentlens(&home, &["report", "--html", file_arg, "--tz", AHEAD])
        .assert()
        .success();
    let page = fs::read_to_string(file).unwrap();
    assert!(page.contains(AHEAD), "no zone in the report");
}
