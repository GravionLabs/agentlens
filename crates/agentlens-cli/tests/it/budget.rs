//! `agentlens budget` on a temporary home: what it prints and the status it ends with. The requests
//! are of the moment of the run, so that they are in the current window whatever the day.

use std::fs;

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::process::agentlens;

/// A home with one request of `priced-model`, which costs 1 USD.
fn home() -> TempDir {
    let home = tempfile::tempdir().unwrap();
    request(&home, "one", "priced-model");
    write_config(
        &home,
        "prices.json",
        r#"{"priced-model": {"input": 1, "output": 1}}"#,
    );
    home
}

/// Adds a session with one request of a million input tokens, made now.
fn request(home: &TempDir, session: &str, model: &str) {
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let line = json!({"sessionId": session, "cwd": "/work/demo", "type": "assistant",
        "timestamp": jiff::Timestamp::now().to_string(), "requestId": session,
        "message": {"id": session, "role": "assistant", "model": model, "content": [],
            "usage": {"input_tokens": 1_000_000, "output_tokens": 0}}});
    fs::write(
        projects.join(format!("{session}.jsonl")),
        format!("{line}\n"),
    )
    .unwrap();
}

fn write_config(home: &TempDir, file: &str, text: &str) {
    let dir = home.path().join(".config/agentlens");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), text).unwrap();
}

/// One budget of the month of `amount` USD.
fn set_budget(home: &TempDir, amount: f64) {
    let file = json!({"budgets": [{"name": "all", "amount_usd": amount, "per": "month"}]});
    write_config(home, "budgets.json", &file.to_string());
}

fn budget(home: &TempDir, args: &[&str]) -> Command {
    let mut cmd = agentlens(home.path());
    cmd.arg("budget").args(args);
    cmd
}

/// The status, standard output and standard error of a run.
fn run(home: &TempDir, args: &[&str]) -> (i32, String, String) {
    let out = budget(home, args).output().unwrap();
    (
        out.status.code().expect("a status"),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn check_tells_the_state_by_the_exit_status_and_prints_the_same_output() {
    let home = home();
    // 1 USD is 10 %, 90.9 % and 200 % of these amounts.
    for (amount, state, status) in [(10.0, "ok", 0), (1.1, "warning", 4), (0.5, "exceeded", 3)] {
        set_budget(&home, amount);
        let (code, table, err) = run(&home, &[]);
        assert_eq!(code, 0, "without --check: {err}");
        for text in ["all", "month", "~$1.00", "projected", state] {
            assert!(table.contains(text), "{text}: {table}");
        }
        let (code, checked, err) = run(&home, &["--check"]);
        assert_eq!(code, status, "{state}: {err}");
        assert!(checked.contains(state), "{checked}");
        assert_eq!(err, "");
    }
}

#[test]
fn without_a_budget_one_line_names_the_file_and_check_says_nothing() {
    let home = home();
    let (code, out, _) = run(&home, &[]);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("budgets.json"), "{out}");
    assert_eq!(run(&home, &["--check"]), (0, String::new(), String::new()));
    let (code, out, _) = run(&home, &["--check", "--format", "json"]);
    assert_eq!(code, 0);
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report, json!({"budgets": []}));
}

#[test]
fn a_broken_budgets_or_price_file_is_status_1() {
    for file in ["budgets.json", "prices.json"] {
        let home = home();
        set_budget(&home, 10.0);
        write_config(&home, file, "{");
        let (code, out, err) = run(&home, &["--check"]);
        assert_eq!(code, 1, "{file}: {err}");
        assert_eq!(out, "");
        assert!(err.contains(file), "{err}");
    }
}

#[test]
fn unpriced_and_unknown_budgets_are_named_and_keep_the_status() {
    let home = home();
    request(&home, "two", "mystery-model");
    set_budget(&home, 10.0);
    let (code, out, err) = run(&home, &["--check"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(
            "Requests without a price, not part of the cost: all: 1 of mystery-model (1)."
        ),
        "{out}"
    );
    assert!(
        err.contains("budget `all` has 1 unpriced requests") && err.contains("mystery-model"),
        "{err}"
    );
    // Without a price for any request the cost is unknown.
    write_config(&home, "prices.json", "{}");
    let (code, out, err) = run(&home, &["--check"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("unknown") && out.contains("n/a"), "{out}");
    assert!(err.contains("budget `all` is unknown"), "{err}");
}

#[test]
fn json_and_csv_are_the_report_of_the_core() {
    let home = home();
    set_budget(&home, 10.0);
    let (_, out, _) = run(&home, &["--format", "json"]);
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["budgets"][0]["estimated_usd"], 1.0);
    assert_eq!(report["budgets"][0]["state"], "ok");
    let (_, out, _) = run(&home, &["--format", "json", "--envelope"]);
    let wrapped: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        wrapped["schema_version"],
        agentlens_core::report::SCHEMA_VERSION
    );
    assert_eq!(wrapped["data"]["budgets"][0]["name"], "all");
    let (_, out, _) = run(&home, &["--format", "csv"]);
    let mut lines = out.lines();
    assert!(
        lines.next().unwrap().starts_with("name,per,amount_usd,"),
        "{out}"
    );
    assert!(
        lines.next().unwrap().starts_with("all,month,10.000000,"),
        "{out}"
    );
}

#[test]
fn the_filter_flags_are_named_as_ignored_and_change_nothing() {
    let home = home();
    set_budget(&home, 0.5);
    let flags = [
        ("--since", "soon"),
        ("--until", "2000-01-01"),
        ("--source", "opencode"),
        ("--project", "/nowhere"),
        ("--session", "none"),
    ];
    let args: Vec<&str> = std::iter::once("--check")
        .chain(flags.iter().flat_map(|(flag, value)| [*flag, *value]))
        .collect();
    let (code, _, err) = run(&home, &args);
    assert_eq!(code, 3, "{err}");
    for (flag, _) in flags {
        assert!(err.contains(&format!("{flag} is ignored")), "{flag}: {err}");
    }
}

#[test]
fn the_zone_applies_to_the_window() {
    let home = home();
    set_budget(&home, 10.0);
    let since = |zone: &str| {
        let (_, out, err) = run(&home, &["--format", "json", "--tz", zone]);
        let report: Value = serde_json::from_str(&out).expect(&err);
        report["budgets"][0]["since"].as_str().unwrap().to_owned()
    };
    assert!(since("UTC").ends_with("T00:00:00Z"));
    // UTC+14 the whole year.
    assert!(since("Pacific/Kiritimati").ends_with("T10:00:00Z"));
    let (code, _, err) = run(&home, &["--tz", "Mars/Olympus"]);
    assert_eq!(code, 1);
    assert!(err.contains("--tz: unknown time zone"), "{err}");
}
