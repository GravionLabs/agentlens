use std::fs;
use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use tempfile::TempDir;

fn fixtures() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../agentlens-core/tests/fixtures/claude_code"
    ))
}

/// A home directory with two Claude Code sessions and three installed skills.
fn home() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in ["skills.jsonl", "basic.jsonl"] {
        fs::copy(fixtures().join(f), projects.join(f)).unwrap();
    }
    for name in ["demo", "orch", "unused"] {
        let d = dir.path().join(format!(".claude/skills/{name}"));
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("SKILL.md"),
            format!(
                "---\nname: {name}\ndescription: Does {name} things\n---\n{}",
                "x".repeat(400)
            ),
        )
        .unwrap();
    }
    dir
}

fn agentlens(home: &TempDir) -> Command {
    crate::process::agentlens(home.path())
}

fn json(cmd: &mut Command) -> Value {
    let out = cmd.assert().success().get_output().stdout.clone();
    serde_json::from_slice(&out).expect("valid JSON on stdout")
}

#[test]
fn help_lists_both_commands_and_the_global_flags() {
    let home = home();
    agentlens(&home).arg("--help").assert().success().stdout(
        predicate::str::contains("scan")
            .and(predicate::str::contains("skills"))
            .and(predicate::str::contains("--since"))
            .and(predicate::str::contains("--source"))
            .and(predicate::str::contains("--project"))
            .and(predicate::str::contains("--format")),
    );
}

/// Runs `args` with `--format json`, bare and with `--envelope`, and checks that the envelope holds
/// the schema version and, byte for byte, the bare output.
fn assert_enveloped(home: &TempDir, args: &[&str]) {
    let run = |extra: &[&str]| {
        let out = agentlens(home)
            .args(args)
            .args(["--format", "json"])
            .args(extra)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        String::from_utf8(out).unwrap()
    };
    let bare = run(&[]);
    let wrapped = run(&["--envelope"]);
    let version = agentlens_core::report::SCHEMA_VERSION;
    assert_eq!(
        wrapped,
        format!(
            "{{\n  \"schema_version\": {version},\n  \"data\": {}\n}}\n",
            bare.trim_end()
        ),
        "{args:?}"
    );
    let v: Value = serde_json::from_str(&wrapped).expect("valid JSON on stdout");
    assert_eq!(v["schema_version"], version);
    assert_eq!(
        v["data"],
        serde_json::from_str::<Value>(&bare).unwrap(),
        "{args:?}"
    );
}

#[test]
fn envelope_wraps_the_json_of_every_command_that_prints_json() {
    let home = home();
    let export = otel_fixture();
    let export = export.to_str().unwrap();
    for args in [
        &["scan"][..],
        &["skills"],
        &["unused"],
        // A period that holds the fixtures whatever the day of the run is.
        &["cost", "--since", "2000-01-01"],
        &["advise"],
        &["compare"],
        &["context"],
        &["efficiency"],
        &["flow"],
        &["flow", "--section", "calls"],
        &["flow", "--section", "calls", "--session", "basic"],
        &["resources"],
        &["tips"],
        &["tips", "--changed-at", "2026-10-01"],
        &["trend", "--since", "2026-10-01", "--until", "2026-11-01"],
        &["import-otel", export],
    ] {
        assert_enveloped(&home, args);
    }
}

#[test]
fn envelope_without_json_is_an_error_and_prints_nothing() {
    let home = home();
    for format in [&[][..], &["--format", "table"], &["--format", "csv"]] {
        agentlens(&home)
            .args(["cost", "--envelope"])
            .args(format)
            .assert()
            .failure()
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains("--format json"));
    }
}

#[test]
fn help_describes_the_envelope_flag() {
    let home = home();
    agentlens(&home).arg("--help").assert().success().stdout(
        predicate::str::contains("--envelope")
            .and(predicate::str::contains("\"schema_version\": N")),
    );
}

#[test]
fn scan_reports_the_found_source_in_a_table() {
    let home = home();
    agentlens(&home)
        .arg("scan")
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code").and(predicate::str::contains("yes")));
}

#[test]
fn scan_json_has_counts_per_source() {
    let home = home();
    let v = json(agentlens(&home).args(["scan", "--format", "json"]));
    let claude = &v.as_array().unwrap()[0];
    assert_eq!(claude["source"], "claude-code");
    assert_eq!(claude["found"], true);
    assert_eq!(claude["sessions"], 2);
    assert_eq!(claude["warnings"], 1, "the bad line in basic.jsonl");
}

#[test]
fn scan_without_any_client_data_says_so() {
    let empty = tempfile::tempdir().unwrap();
    agentlens(&empty)
        .arg("scan")
        .assert()
        .success()
        .stdout(predicate::str::contains("no").and(predicate::str::contains("does not exist")));
}

#[test]
fn skills_table_marks_estimates_and_lists_unused_skills() {
    let home = home();
    agentlens(&home).arg("skills").assert().success().stdout(
        predicate::str::contains("demo")
            .and(predicate::str::contains("orch"))
            .and(predicate::str::contains("unused"))
            .and(predicate::str::contains("~"))
            .and(predicate::str::contains("estimated")),
    );
}

#[test]
fn skills_json_is_the_skill_report() {
    let home = home();
    let v = json(agentlens(&home).args(["skills", "--format", "json"]));
    assert_eq!(v["sessions"], 2);
    let names: Vec<_> = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["demo", "orch", "unused"]);
    assert_eq!(v["skills"][0]["invocations"], 1);
}

#[test]
fn skills_csv_has_one_row_per_skill() {
    let home = home();
    let out = agentlens(&home)
        .args(["skills", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    let mut lines = text.lines();
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("skill,in_inventory,uses,sessions,load_tokens,load_measured")
    );
    assert_eq!(lines.count(), 3);
}

#[test]
fn since_in_the_future_selects_no_sessions() {
    let home = home();
    let v = json(agentlens(&home).args(["skills", "--format", "json", "--since", "2999-01-01"]));
    assert_eq!(v["sessions"], 0);
}

#[test]
fn until_closes_the_period_on_the_fixture_sessions() {
    let home = home();
    let sessions = |args: &[&str]| {
        let mut cmd = agentlens(&home);
        cmd.args(["skills", "--format", "json"]).args(args);
        json(&mut cmd)["sessions"].clone()
    };
    // The sessions ran on 2026-10-01 (10:00-10:02 and 11:00-11:06).
    assert_eq!(sessions(&["--until", "2026-10-02"]), 2);
    assert_eq!(sessions(&["--until", "2026-10-01"]), 0);
    assert_eq!(
        sessions(&["--since", "2026-10-01", "--until", "2026-10-02"]),
        2
    );
    assert_eq!(
        sessions(&[
            "--since",
            "2026-10-01T10:30:00Z",
            "--until",
            "2026-10-01T12:00:00Z"
        ]),
        1
    );
    assert_eq!(
        sessions(&["--since", "2026-10-02", "--until", "2026-10-03"]),
        0
    );
}

#[test]
fn a_relative_until_counts_back_from_now() {
    let home = home();
    let sessions = |args: &[&str]| {
        let mut cmd = agentlens(&home);
        cmd.args(["skills", "--format", "json"]).args(args);
        json(&mut cmd)["sessions"].clone()
    };
    // The sessions are from October 2026: an hour ago is after them, 3000 days ago long before.
    assert_eq!(sessions(&["--since", "3000d", "--until", "1h"]), 2);
    assert_eq!(sessions(&["--until", "3000d"]), 0);
}

#[test]
fn until_not_after_since_fails_naming_both() {
    let home = home();
    agentlens(&home)
        .args(["skills", "--since", "2026-10-02", "--until", "2026-10-01"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--until").and(predicate::str::contains("--since")));
    agentlens(&home)
        .args(["skills", "--since", "2026-10-02", "--until", "2026-10-02"])
        .assert()
        .failure();
}

#[test]
fn invalid_until_fails_with_a_hint() {
    let home = home();
    agentlens(&home)
        .args(["skills", "--until", "soon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--until").and(predicate::str::contains("30d")));
}

#[test]
fn project_filter_keeps_only_sessions_below_the_directory() {
    let home = home();
    let v = json(agentlens(&home).args(["skills", "--format", "json", "--project", "/work/demo"]));
    assert_eq!(v["sessions"], 2);
    let v = json(agentlens(&home).args(["skills", "--format", "json", "--project", "/elsewhere"]));
    assert_eq!(v["sessions"], 0);
}

#[test]
fn source_filter_rejects_unknown_ids_and_accepts_known_ones() {
    let home = home();
    agentlens(&home)
        .args(["skills", "--source", "nope"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown source"));
    let v = json(agentlens(&home).args(["skills", "--format", "json", "--source", "copilot-cli"]));
    assert_eq!(v["sessions"], 0);
}

#[test]
fn invalid_since_fails_with_a_hint() {
    let home = home();
    agentlens(&home)
        .args(["skills", "--since", "soon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("30d"));
    agentlens(&home)
        .args(["skills", "--since", "soon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--since: cannot parse"));
}

fn home_with_context() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fs::copy(
        fixtures().join("context.jsonl"),
        projects.join("context.jsonl"),
    )
    .unwrap();
    dir
}

#[test]
fn context_json_groups_by_kind_and_owner() {
    let home = home_with_context();
    let v = json(agentlens(&home).args(["context", "--kind", "tools", "--format", "json"]));
    let rows = v["rows"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["kind"] != "instruction-file"));
    let srv = rows
        .iter()
        .find(|r| r["kind"] == "tool-listing" && r["owner"] == "srv")
        .unwrap();
    // Two listed tools of 15 and 14 bytes -> 4 + 4 tokens, three requests follow each.
    assert_eq!(srv["tokens"]["count"], 8);
    assert_eq!(
        srv["tokens"]["measured"], false,
        "taken from the size in bytes"
    );
    assert_eq!(srv["requests"], 6, "summed over both items");
    assert_eq!(srv["overhead_tokens"]["count"], 24);
    assert_eq!(srv["overhead_tokens"]["measured"], false);
    assert_eq!(v["first_request"]["claude-code"]["max_tokens"], 1010);
}

#[test]
fn context_instructions_view_and_csv() {
    let home = home_with_context();
    let out = agentlens(&home)
        .args(["context", "--kind", "instructions", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        lines.next().unwrap(),
        "source,project,kind,owner,items,bytes,tokens,requests,overhead_tokens,tokens_measured"
    );
    assert_eq!(
        lines.next().unwrap(),
        "claude-code,/work/demo,instruction-file,/work/demo/CLAUDE.md,1,400,100,3,300,false"
    );
    assert!(lines.next().is_none());
}

#[test]
fn context_table_marks_estimates_and_unavailable_sources() {
    let home = home_with_context();
    agentlens(&home)
        .arg("context")
        .assert()
        .success()
        .stdout(predicate::str::contains("~100"))
        .stdout(predicate::str::contains("first request"));
}

#[test]
fn unused_lists_idle_agents_and_mcp_servers_with_their_cost() {
    let home = home_with_context();
    let agents = home.path().join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(
        agents.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews code\n---\nbody",
    )
    .unwrap();
    fs::write(
        home.path().join(".claude.json"),
        r#"{"mcpServers":{"srv":{"command":"never-read"}}}"#,
    )
    .unwrap();
    let v = json(agentlens(&home).args(["unused", "--since", "2026-01-01", "--format", "json"]));
    let items = v["items"].as_array().unwrap();
    let find = |kind: &str, name: &str| {
        items
            .iter()
            .find(|i| i["kind"] == kind && i["name"] == name)
            .unwrap_or_else(|| panic!("{kind} {name} missing"))
    };
    let agent = find("agent", "reviewer");
    assert_eq!(agent["uses"], 0);
    // "reviewerReviews code" = 20 characters = 5 tokens, three requests.
    assert_eq!(agent["overhead_tokens"]["count"], 15);
    assert_eq!(agent["overhead_tokens"]["measured"], false);
    let server = find("mcp-server", "srv");
    assert_eq!(server["uses"], 0);
    // Listings 2 x 4 tokens, definition 38 and instructions 75 tokens, three requests each.
    assert_eq!(server["overhead_tokens"]["count"], 363);
    assert!(!v.to_string().contains("never-read"));
}

#[test]
fn unused_and_advise_say_which_agents_and_commands_name_an_unused_skill() {
    let home = home();
    let agents = home.path().join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(
        agents.join("flow.md"),
        "---\nname: flow\ndescription: Flow\n---\nRuns the unused skill and my-orch-helper.",
    )
    .unwrap();
    let commands = home.path().join(".claude/commands");
    fs::create_dir_all(&commands).unwrap();
    fs::write(commands.join("ship.md"), "Run unused first.").unwrap();

    let v = json(agentlens(&home).args(["unused", "--since", "2026-01-01", "--format", "json"]));
    let idle = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "skill" && i["name"] == "unused")
        .unwrap();
    assert_eq!(
        idle["referenced_by"],
        serde_json::json!([
            {"kind": "agent", "name": "flow"},
            {"kind": "command", "name": "ship"}
        ])
    );
    // Items that nothing names have no `referenced_by` at all.
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["name"] != "unused")
            .all(|i| i.get("referenced_by").is_none())
    );
    agentlens(&home)
        .args(["unused", "--since", "2026-01-01"])
        .assert()
        .success()
        .stdout(predicate::str::contains("agent flow, command ship"));

    let a = json(agentlens(&home).args(["advise", "--since", "2026-01-01", "--format", "json"]));
    let finding = a["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "unused-skills")
        .unwrap();
    assert!(
        finding["items"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("referenced by agent flow, command ship")
    );
}

#[test]
fn advise_lists_mcp_servers_by_their_static_context() {
    let home = home_with_context();
    let a = json(agentlens(&home).args(["advise", "--since", "2026-01-01", "--format", "json"]));
    let f = a["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "costly-mcp-servers")
        .expect("the finding");
    assert_eq!(f["items"][0]["name"], "srv");
    // The same 363 estimated tokens as `unused` shows for this server.
    assert_eq!(f["items"][0]["tokens"]["count"], 363);
    assert_eq!(f["items"][0]["tokens"]["measured"], false);
    assert!(
        f["items"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("0 tool calls")
    );
    agentlens(&home)
        .args(["advise", "--since", "2026-01-01"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Costly MCP servers (1)"));
}

#[test]
fn unused_hides_used_items_unless_all_is_given() {
    let home = home();
    let csv = |args: &[&str]| {
        let out = agentlens(&home)
            .args(args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        String::from_utf8(out).unwrap()
    };
    let idle = csv(&["unused", "--since", "2026-01-01", "--format", "csv"]);
    let all = csv(&[
        "unused",
        "--since",
        "2026-01-01",
        "--all",
        "--format",
        "csv",
    ]);
    assert!(idle.contains("skill,unused,"));
    assert!(!idle.contains("skill,demo,"), "{idle}");
    assert!(all.contains("skill,demo,"), "{all}");
}

#[test]
fn unused_window_is_set_with_days_and_overridden_by_since() {
    let home = home();
    // The fixture sessions are from October 2026, so a one-day window is empty.
    let v = json(agentlens(&home).args(["unused", "--days", "1", "--format", "json"]));
    assert_eq!(v["sessions"], 0);
    let v = json(agentlens(&home).args([
        "unused",
        "--days",
        "1",
        "--since",
        "2026-01-01",
        "--format",
        "json",
    ]));
    assert!(v["sessions"].as_u64().unwrap() > 0);
}

#[test]
fn unused_days_are_counted_back_from_until_and_ignored_with_since() {
    let home = home();
    let sessions = |args: &[&str]| {
        let mut cmd = agentlens(&home);
        cmd.arg("unused").args(args).args(["--format", "json"]);
        json(&mut cmd)["sessions"].clone()
    };
    // One day before 2026-10-02 holds the sessions of October 1; before 2026-10-01 nothing.
    assert_eq!(sessions(&["--days", "1", "--until", "2026-10-02"]), 2);
    assert_eq!(sessions(&["--days", "1", "--until", "2026-10-01"]), 0);
    // The default of 30 days is counted from --until too, not from now: counted from now it would
    // still reach the sessions of October 1 for the first and be empty for the second.
    assert_eq!(sessions(&["--until", "2026-12-31"]), 0);
    assert_eq!(sessions(&["--until", "2026-10-25"]), 2);
    assert_eq!(sessions(&["--days", "100", "--until", "2027-06-01"]), 0);
    // --since wins over --days.
    assert_eq!(
        sessions(&[
            "--days",
            "1",
            "--since",
            "2026-09-01",
            "--until",
            "2026-10-02"
        ]),
        2
    );
}

/// [`home_with_context`] with a window of 200,000 tokens for its made-up model in the user file.
fn home_with_context_and_window() -> TempDir {
    let home = home_with_context();
    user_prices(&home, r#"{"claude-test": {"context_window": 200000}}"#);
    home
}

fn user_prices(home: &TempDir, text: &str) {
    let file = home.path().join(".config/agentlens/prices.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[test]
fn flow_goes_on_with_the_bundled_tables_when_the_price_file_is_broken() {
    let home = home_with_context();
    user_prices(&home, "{ nope");
    for section in ["growth", "calls"] {
        agentlens(&home)
            .args(["flow", "--section", section])
            .assert()
            .success()
            .stderr(predicate::str::contains("warning: cannot load prices"))
            .stderr(predicate::str::contains("the bundled prices are used"));
    }
}

#[test]
fn flow_growth_reports_measured_context_sizes_and_compactions() {
    let home = home_with_context_and_window();
    let v = json(agentlens(&home).args(["flow", "--section", "growth", "--format", "json"]));
    let g = &v["growth"]["sessions"][0];
    assert_eq!(g["requests"], 3);
    assert_eq!(g["first_tokens"], 1010);
    assert_eq!(g["peak_tokens"], 1060);
    assert_eq!(g["last_tokens"], 820);
    assert_eq!(g["compactions"], serde_json::json!([1060]));
    assert_eq!(g["window"], 200_000);
    assert_eq!(g["window_basis"], "documented");
    assert_eq!(g["near_limit"], false);
    // No file tool in the fixture: a count from tool calls, 0 and not n/a for a supported source.
    assert_eq!(g["files_written"], 0);
    assert_eq!(g["files_read"], 0);
    assert_eq!(g["files_measured"], false);
}

#[test]
fn flow_csv_and_table_have_one_row_per_session() {
    let home = home_with_context_and_window();
    let out = agentlens(&home)
        .args(["flow", "--section", "growth", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .contains(",3,1010,820,1060,1,1060,false,0,0,false")
    );
    assert!(
        text.lines()
            .next()
            .unwrap()
            .ends_with("files_written,files_read,files_measured,ended_in_period")
    );
    agentlens(&home)
        .arg("flow")
        .assert()
        .success()
        .stdout(predicate::str::contains("Context growth"))
        .stdout(predicate::str::contains("1,060"))
        .stdout(predicate::str::contains("files written"))
        .stdout(predicate::str::contains("~0"));
}

#[test]
fn flow_errors_section_counts_failures_and_loops() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let line = |ts: &str, id: &str, status_error: bool| {
        // An assistant tool call followed by its result.
        format!(
            "{{\"sessionId\":\"e1\",\"cwd\":\"/work/demo\",\"timestamp\":\"{ts}\",\"type\":\"assistant\",\"isSidechain\":false,\"requestId\":\"{id}\",\"message\":{{\"id\":\"m{id}\",\"role\":\"assistant\",\"model\":\"claude-test-1\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"t{id}\",\"name\":\"Bash\",\"input\":{{\"command\":\"make all\"}}}}],\"usage\":{{\"input_tokens\":1,\"output_tokens\":1}}}}}}\n{{\"sessionId\":\"e1\",\"cwd\":\"/work/demo\",\"timestamp\":\"{ts}\",\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"t{id}\",\"is_error\":{status_error},\"content\":\"x\"}}]}}}}\n"
        )
    };
    let body = [
        line("2026-10-03T10:00:01Z", "1", true),
        line("2026-10-03T10:00:02Z", "2", true),
        line("2026-10-03T10:00:03Z", "3", false),
    ]
    .concat();
    fs::write(projects.join("errors.jsonl"), body).unwrap();
    let v = json(agentlens(&home).args(["flow", "--section", "errors", "--format", "json"]));
    let bash = v["errors"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tool"] == "Bash")
        .unwrap();
    assert_eq!(
        (bash["calls"].as_u64(), bash["errors"].as_u64()),
        (Some(3), Some(2))
    );
    assert_eq!(bash["loops"], 1);
    assert_eq!(v["errors"]["loops"][0]["input"], "make");
    assert!(v.get("growth").is_none());
    agentlens(&home)
        .args(["flow", "--section", "errors"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Retry loops"))
        .stdout(predicate::str::contains("66.7%"));
}

#[test]
fn flow_csv_needs_a_section() {
    let home = home_with_context();
    agentlens(&home)
        .args(["flow", "--format", "csv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--section"));
}

#[test]
fn flow_hooks_section_sums_runtime_and_lists_sources_without_data() {
    let home = home();
    let dir = home.path().join(".copilot/session-state/cp-1");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(
        fixtures().join("../copilot_cli/with_store.jsonl"),
        dir.join("events.jsonl"),
    )
    .unwrap();
    let v = json(agentlens(&home).args(["flow", "--section", "hooks", "--format", "json"]));
    let hooks = v["hooks"]["hooks"].as_array().unwrap();
    let post = hooks.iter().find(|h| h["hook"] == "postToolUse").unwrap();
    assert_eq!(
        (
            post["runs"].as_u64(),
            post["unknown"].as_u64(),
            post["total_ms"].as_u64()
        ),
        (Some(2), Some(1), Some(250))
    );
    let pre = hooks.iter().find(|h| h["hook"] == "preToolUse").unwrap();
    assert_eq!(
        (pre["failures"].as_u64(), pre["total_ms"].as_u64()),
        (Some(1), Some(500))
    );
    let perms = &v["hooks"]["permissions"][0];
    assert_eq!(
        (
            perms["prompts"].as_u64(),
            perms["answered"].as_u64(),
            perms["total_wait_ms"].as_u64()
        ),
        (Some(2), Some(1), Some(1500))
    );
    assert_eq!(v["hooks"]["unavailable"]["claude-code"], 2);
    agentlens(&home)
        .args(["flow", "--section", "hooks"])
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code: not available"));
    let csv = agentlens(&home)
        .args(["flow", "--section", "hooks", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        String::from_utf8(csv)
            .unwrap()
            .contains("copilot-cli,preToolUse,1,1,0,500")
    );
}

fn price_file(home: &TempDir) -> std::path::PathBuf {
    let path = home.path().join("prices.json");
    fs::write(
        &path,
        r#"{"claude-test":{"input":1,"output":2,"cache_read":0.5,"cache_write":1.5}}"#,
    )
    .unwrap();
    path
}

#[test]
fn cost_uses_the_price_file_and_marks_computed_values() {
    let home = home_with_context();
    let file = price_file(&home);
    let v = json(
        agentlens(&home)
            .args(["cost", "--format", "json", "--prices"])
            .arg(&file),
    );
    let row = &v["rows"][0];
    assert_eq!(row["key"], "claude-test-1");
    assert_eq!(row["requests"], 3);
    // (40 x 1 + 15 x 2 + 1000 x 0.5 + 1850 x 1.5) / 1e6
    assert!((row["estimated_usd"].as_f64().unwrap() - 0.003345).abs() < 1e-9);
    assert_eq!(row["measured_usd"], 0.0);
    assert_eq!(v["unpriced_models"].as_object().unwrap().len(), 0);
    agentlens(&home)
        .args(["cost", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("~$0.00"))
        .stdout(predicate::str::contains("computed from the price table"));
}

#[test]
fn session_filter_limits_cost_to_one_session_and_unknown_ids_are_empty() {
    let home = home();
    let all = json(agentlens(&home).args(["cost", "--format", "json"]));
    let one = json(agentlens(&home).args(["cost", "--format", "json", "--session", "basic"]));
    assert!(one["total"]["requests"].as_u64() < all["total"]["requests"].as_u64());
    assert!(one["total"]["requests"].as_u64() > Some(0));
    let none = json(agentlens(&home).args(["cost", "--format", "json", "--session", "nope"]));
    assert_eq!(none["total"]["requests"], 0);
}

#[test]
fn cost_lists_models_without_a_price_instead_of_guessing() {
    let home = home_with_context();
    let v = json(agentlens(&home).args(["cost", "--format", "json"]));
    assert_eq!(v["unpriced_models"]["claude-test-1"], 3);
    assert_eq!(v["total"]["unpriced_requests"], 3);
    agentlens(&home)
        .arg("cost")
        .assert()
        .success()
        .stdout(predicate::str::contains("unpriced"))
        .stdout(predicate::str::contains("No price for: claude-test-1 (3)"));
}

#[test]
fn cost_by_day_has_a_row_per_day_oldest_first_without_outcome_columns() {
    let home = home_with_context();
    let args = [
        "cost",
        "--by",
        "day",
        "--tz",
        "UTC",
        "--since",
        "2026-09-30",
        "--until",
        "2026-10-03",
    ];
    let v = json(agentlens(&home).args(args).args(["--format", "json"]));
    let rows = v["rows"].as_array().unwrap();
    let days: Vec<(&str, u64)> = rows
        .iter()
        .map(|r| (r["key"].as_str().unwrap(), r["requests"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        days,
        [("2026-09-30", 0), ("2026-10-01", 0), ("2026-10-02", 3)]
    );

    let out = agentlens(&home)
        .args(args)
        .args(["--format", "csv"])
        .assert()
        .success();
    let csv = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "day,requests,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,measured_usd,estimated_usd,unpriced_requests,premium_requests,ai_credits"
    );
    assert!(lines[1].starts_with("2026-09-30,0,0,0,0,0,0.000000,0.000000,0,0,"));
    assert!(lines[3].starts_with("2026-10-02,3,"), "{csv}");
    assert_eq!(lines.len(), 4);

    agentlens(&home).args(args).assert().success().stdout(
        predicate::str::contains("2026-10-02")
            .and(predicate::str::contains("per commit").not())
            .and(predicate::str::contains("pull requests").not()),
    );
}

#[test]
fn cost_says_when_a_model_was_priced_as_another_version() {
    // `claude-test-1` reads as version 1 of `claude-test`; an entry of its own is not marked.
    let home = home_with_context();
    let file = price_file(&home);
    let line = "Priced as another version: claude-test-1 as claude-test (3 requests).";
    let v = json(
        agentlens(&home)
            .args(["cost", "--format", "json", "--prices"])
            .arg(&file),
    );
    assert_eq!(
        v["priced_as_models"]["claude-test-1"],
        serde_json::json!({"priced_as": "claude-test", "requests": 3})
    );
    assert_eq!(v["rows"][0]["priced_as"]["claude-test-1"], "claude-test");
    assert_eq!(v["total"]["priced_as"]["claude-test-1"], "claude-test");
    for by in ["model", "project", "branch", "issue", "session"] {
        agentlens(&home)
            .args(["cost", "--by", by, "--prices"])
            .arg(&file)
            .assert()
            .success()
            .stdout(predicate::str::contains(line))
            // The one row of the grouping and the total.
            .stdout(predicate::str::contains("~$0.00 (priced as claude-test)").count(2));
    }
    agentlens(&home)
        .args(["cost", "--what-if", "claude-test", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("(priced as claude-test)").count(4));

    let exact = home.path().join("exact.json");
    fs::write(&exact, r#"{"claude-test-1":{"input":1,"output":2}}"#).unwrap();
    agentlens(&home)
        .args(["cost", "--prices"])
        .arg(&exact)
        .assert()
        .success()
        .stdout(predicate::str::contains("(priced as").not())
        .stdout(predicate::str::contains("Priced as another version").not());
}

#[test]
fn cost_csv_and_a_broken_price_file() {
    let home = home_with_context();
    let file = price_file(&home);
    let out = agentlens(&home)
        .args(["cost", "--format", "csv", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.lines()
            .next()
            .unwrap()
            .starts_with("model,requests,input_tokens")
    );
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .starts_with("claude-test-1,3,40,15,1000,1850,0.000000,0.003345,0,")
    );
    let bad = home.path().join("bad.json");
    fs::write(&bad, "{ nope").unwrap();
    agentlens(&home)
        .args(["cost", "--prices"])
        .arg(&bad)
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot load prices"));
}

#[test]
fn cost_can_be_grouped_by_project_branch_and_issue() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let text = fs::read_to_string(fixtures().join("context.jsonl")).unwrap();
    fs::write(
        projects.join("a.jsonl"),
        text.replace("\"main\"", "\"feat/42-login\""),
    )
    .unwrap();
    fs::write(projects.join("b.jsonl"), text.replace("ctx1", "ctx2")).unwrap();
    let file = price_file(&home);
    let keys = |by: &str| -> Vec<String> {
        let v = json(
            agentlens(&home)
                .args(["cost", "--format", "json", "--by", by, "--prices"])
                .arg(&file),
        );
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["key"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(keys("project"), ["/work/demo"]);
    let mut branches = keys("branch");
    branches.sort();
    assert_eq!(branches, ["feat/42-login", "main"]);
    let mut issues = keys("issue");
    issues.sort();
    assert_eq!(issues, ["#42", "(unassigned)"]);
    let v = json(
        agentlens(&home)
            .args(["cost", "--format", "json", "--by", "issue", "--prices"])
            .arg(&file),
    );
    assert_eq!(v["total"]["requests"], 6);
    agentlens(&home)
        .args(["cost", "--by", "issue", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("issue"))
        .stdout(predicate::str::contains("#42"));
    let csv = agentlens(&home)
        .args(["cost", "--format", "csv", "--by", "branch", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        String::from_utf8(csv)
            .unwrap()
            .starts_with("branch,requests")
    );
}

#[test]
fn cost_relates_the_cost_to_commits_and_leaves_the_model_grouping_alone() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let text = fs::read_to_string(fixtures().join("context.jsonl")).unwrap();
    let commit = r#"{"sessionId":"ctx1","cwd":"/work/demo","gitBranch":"main","timestamp":"2026-10-02T09:00:40Z","type":"assistant","isSidechain":false,"requestId":"r9","message":{"id":"m9","role":"assistant","model":"claude-test-1","content":[{"type":"tool_use","id":"t9","name":"Bash","input":{"command":"git commit -m \"feat: x\""}}]}}"#;
    fs::write(projects.join("a.jsonl"), format!("{text}{commit}\n")).unwrap();
    let file = price_file(&home);
    let run = |by: &str, format: &str| {
        agentlens(&home)
            .args(["cost", "--format", format, "--by", by, "--prices"])
            .arg(&file)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone()
    };
    let project: serde_json::Value = serde_json::from_slice(&run("project", "json")).unwrap();
    let row = &project["rows"][0];
    assert_eq!(row["commits"], 1);
    assert_eq!(row["pull_requests"], 0);
    assert_eq!(row["outcome_measured"], false, "read from a tool call");
    let cost = row["estimated_usd"].as_f64().unwrap();
    assert!((row["usd_per_commit"].as_f64().unwrap() - cost).abs() < 1e-9);
    assert!(
        row.get("usd_per_pull_request").is_none(),
        "no pull request, no cost per pull request"
    );
    let table = String::from_utf8(run("project", "table")).unwrap();
    assert!(table.contains("per commit"), "{table}");
    assert!(table.contains("~$0.00"), "an estimate has a tilde: {table}");
    assert!(table.contains("n/a"), "{table}");
    let csv = String::from_utf8(run("project", "csv")).unwrap();
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with("usd_per_pull_request,outcome_cost_estimated")
    );
    let model: serde_json::Value = serde_json::from_slice(&run("model", "json")).unwrap();
    assert!(model["rows"][0].get("commits").is_none());
    assert!(model["total"].get("usd_per_commit").is_none());
    let table = String::from_utf8(run("model", "table")).unwrap();
    assert!(!table.contains("per commit"), "{table}");
    let csv = String::from_utf8(run("model", "csv")).unwrap();
    assert!(!csv.contains("commits"), "{csv}");
}

#[test]
fn cost_by_issue_falls_back_to_the_commit_message_when_the_branch_has_none() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let text = fs::read_to_string(fixtures().join("context.jsonl")).unwrap();
    let commit = |id: &str, branch: &str| {
        format!(
            r#"{{"sessionId":"{id}","cwd":"/work/demo","gitBranch":"{branch}","timestamp":"2026-10-02T09:00:40Z","type":"assistant","isSidechain":false,"requestId":"r9","message":{{"id":"m9","role":"assistant","model":"claude-test-1","content":[{{"type":"tool_use","id":"t9","name":"Bash","input":{{"command":"git add a.rs && git commit -m \"feat: x (#502)\""}}}}]}}}}"#
        )
    };
    let on = |id: &str, branch: &str| {
        let body = text
            .replace("ctx1", id)
            .replace("\"main\"", &format!("\"{branch}\""));
        format!("{body}{}\n", commit(id, branch))
    };
    fs::write(projects.join("a.jsonl"), on("ctx1", "release/next")).unwrap();
    fs::write(projects.join("b.jsonl"), on("ctx2", "feat/42-login")).unwrap();
    let file = price_file(&home);
    let by = |by: &str| {
        json(
            agentlens(&home)
                .args(["cost", "--format", "json", "--by", by, "--prices"])
                .arg(&file),
        )
    };
    let issues = by("issue");
    let mut rows: Vec<(String, String)> = issues["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["key"].as_str().unwrap().into(),
                r["issue_source"].as_str().unwrap().into(),
            )
        })
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            ("#42".into(), "branch".into()),
            ("#502".into(), "commit".into())
        ],
        "a branch match wins over a commit match"
    );
    let sessions = by("session");
    let mut sessions: Vec<(String, String, String)> = sessions["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["session"].as_str().unwrap().into(),
                s["issue"].as_str().unwrap().into(),
                s["issue_source"].as_str().unwrap().into(),
            )
        })
        .collect();
    sessions.sort();
    assert_eq!(
        sessions,
        [
            ("a".into(), "#502".into(), "commit".into()),
            ("b".into(), "#42".into(), "branch".into()),
        ]
    );
    let models = by("model");
    assert!(models["rows"][0].get("issue_source").is_none());
}

#[test]
fn efficiency_reports_cache_hit_rate_and_subagent_share() {
    let home = home_with_context();
    let file = price_file(&home);
    let v = json(
        agentlens(&home)
            .args([
                "efficiency",
                "--format",
                "json",
                "--by",
                "session",
                "--prices",
            ])
            .arg(&file),
    );
    let row = &v["cache"][0];
    assert_eq!(row["key"], "context");
    assert_eq!(
        (
            row["input"].as_u64(),
            row["cache_read"].as_u64(),
            row["cache_write"].as_u64()
        ),
        (Some(40), Some(1000), Some(1850))
    );
    assert!((row["hit_rate"].as_f64().unwrap() - 1000.0 / 2890.0).abs() < 1e-9);
    let share = &v["subagents"][0];
    assert_eq!(
        (
            share["requests"].as_u64(),
            share["subagent_requests"].as_u64()
        ),
        (Some(3), Some(0))
    );
    assert!(
        share["usd"].as_f64().unwrap() > 0.0,
        "the price file prices the fixture model"
    );
    agentlens(&home)
        .args(["efficiency", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("34.6%"))
        .stdout(predicate::str::contains("Subagent share"));
}

#[test]
fn efficiency_prints_the_roles_table_and_its_csv() {
    let home = home_with_context();
    let file = price_file(&home);
    agentlens(&home)
        .args(["efficiency", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("Roles"))
        .stdout(predicate::str::contains("first request context"))
        .stdout(predicate::str::contains("main"));
    let out = agentlens(&home)
        .args(["efficiency", "--format", "csv", "--section", "roles"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("role,kind,runs,requests,requests_per_run,"));
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .starts_with("main,main,1,3,3.00,")
    );
}

#[test]
fn efficiency_csv_needs_a_section_and_sections_filter_the_text() {
    let home = home_with_context();
    agentlens(&home)
        .args(["efficiency", "--format", "csv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "--format csv holds one table; choose it with --section cache|roles",
        ));
    agentlens(&home)
        .args(["efficiency", "--section", "roles"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Roles"))
        .stdout(predicate::str::contains("Cache hit rate").not());
    agentlens(&home)
        .args(["efficiency", "--section", "cache"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Cache hit rate"))
        .stdout(predicate::str::contains("Roles").not());
}

#[test]
fn efficiency_csv_and_grouping_by_project() {
    let home = home_with_context();
    let out = agentlens(&home)
        .args([
            "efficiency",
            "--by",
            "project",
            "--format",
            "csv",
            "--section",
            "cache",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with(
        "key,source,requests,input_tokens,cache_read_tokens,cache_write_tokens,hit_rate"
    ));
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .starts_with("/work/demo,claude-code,3,40,1000,1850,0.346021")
    );
}

#[test]
fn cost_what_if_reprices_the_same_tokens() {
    let home = home_with_context();
    let file = price_file(&home);
    let v = json(
        agentlens(&home)
            .args([
                "cost",
                "--format",
                "json",
                "--what-if",
                "claude-sonnet-5-5",
                "--prices",
            ])
            .arg(&file),
    );
    let w = &v["what_if"];
    assert_eq!(w["target"], "claude-sonnet-5-5");
    // (40 x 2 + 15 x 10 + 1000 x 0.1 + 1850 x 2.5) / 1e6
    assert!((w["total"]["what_if_usd"].as_f64().unwrap() - 0.004955).abs() < 1e-9);
    assert!((w["total"]["actual_usd"].as_f64().unwrap() - 0.003345).abs() < 1e-9);
    assert_eq!(w["total"]["excluded_requests"], 0);
    agentlens(&home)
        .args(["cost", "--what-if", "claude-sonnet-5-5", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "What if everything ran on claude-sonnet-5-5?",
        ))
        .stdout(predicate::str::contains("+48%"));
    let csv = agentlens(&home)
        .args([
            "cost",
            "--format",
            "csv",
            "--what-if",
            "claude-sonnet-5-5",
            "--prices",
        ])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        String::from_utf8(csv)
            .unwrap()
            .starts_with("model,requests,actual_usd,what_if_usd,excluded_requests")
    );
}

#[test]
fn cost_what_if_needs_a_priced_model() {
    let home = home_with_context();
    agentlens(&home)
        .args(["cost", "--what-if", "no-such-model"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("no price for the what-if model"));
}

#[test]
fn cost_without_estimates_what_a_listing_adds_and_csv_takes_its_table() {
    let home = home();
    let file = price_file(&home);
    let v = json(
        agentlens(&home)
            .args([
                "cost",
                "--format",
                "json",
                "--without",
                "skill:demo",
                "--without",
                "skill:nope",
                "--what-if",
                "claude-test",
                "--prices",
            ])
            .arg(&file),
    );
    let row = &v["without"]["rows"][0];
    assert_eq!(row["item"], "demo");
    assert_eq!(row["kind"], "skill");
    assert_eq!(row["tokens"]["count"], 60);
    assert_eq!(row["tokens"]["measured"], false);
    assert_eq!(row["requests"], 4);
    assert_eq!(row["unpriced_requests"], 1);
    assert!(row["cost_usd"].as_f64().unwrap() > 0.0);
    assert_eq!(v["without"]["total"]["tokens"]["count"], 60);
    assert_eq!(v["without"]["warnings"].as_array().unwrap().len(), 1);
    assert!(
        v["without"]["notes"].to_string().contains("not removed"),
        "the note names the limits"
    );
    assert_eq!(v["what_if"]["target"], "claude-test", "both reports");

    agentlens(&home)
        .args([
            "cost",
            "--without",
            "skill:demo",
            "--without",
            "skill:nope",
            "--prices",
        ])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "What would removing these items save?",
        ))
        .stdout(predicate::str::contains("~60"))
        .stderr(predicate::str::contains(
            "nothing installed matches `skill:nope`",
        ));
    let csv = agentlens(&home)
        .args([
            "cost",
            "--format",
            "csv",
            "--without",
            "skill:demo",
            "--what-if",
            "claude-test",
            "--prices",
        ])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8(csv).unwrap().starts_with(
        "item,kind,installations,requests,estimated_tokens,estimated_usd,unpriced_requests\ndemo,skill,1,4,60,"
    ));
}

#[test]
fn cost_without_needs_kind_and_name() {
    let home = home();
    agentlens(&home)
        .args(["cost", "--without", "demo"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("KIND:NAME"));
}

fn home_with_two_clients() -> TempDir {
    let home = home_with_context();
    let dir = home.path().join(".copilot/session-state/cp-1");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(
        fixtures().join("../copilot_cli/with_store.jsonl"),
        dir.join("events.jsonl"),
    )
    .unwrap();
    home
}

#[test]
fn compare_joins_the_clients_over_the_same_sessions() {
    let home = home_with_two_clients();
    let v = json(agentlens(&home).args(["compare", "--format", "json"]));
    let sources = v["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    let cc = sources
        .iter()
        .find(|s| s["source"] == "claude-code")
        .unwrap();
    assert_eq!(
        (
            cc["requests"].as_u64(),
            cc["input_tokens"].as_u64(),
            cc["output_tokens"].as_u64()
        ),
        (Some(3), Some(2890), Some(15))
    );
    assert!((cc["cache_hit_rate"].as_f64().unwrap() - 1000.0 / 2890.0).abs() < 1e-9);
    assert!(
        cc["tool_error_rate"].is_null(),
        "no tool call has an outcome in this fixture"
    );
    let cp = sources
        .iter()
        .find(|s| s["source"] == "copilot-cli")
        .unwrap();
    assert_eq!(
        (cp["tool_calls"].as_u64(), cp["tool_errors"].as_u64()),
        (Some(2), Some(1))
    );
    assert!((cp["tool_error_rate"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert_eq!(cp["skill_invocations"], 2);
    assert!(
        cp["cache_hit_rate"].is_null(),
        "shutdown totals carry no cache tokens"
    );
}

#[test]
fn compare_table_and_csv_show_missing_values_as_not_available() {
    let home = home_with_two_clients();
    agentlens(&home)
        .arg("compare")
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code"))
        .stdout(predicate::str::contains("copilot-cli"))
        .stdout(predicate::str::contains("n/a"))
        .stdout(predicate::str::contains("skill overhead (est.)"));
    let out = agentlens(&home)
        .args(["compare", "--format", "csv", "--source", "copilot-cli"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.lines().count(), 2, "only the selected source");
    assert!(
        text.lines()
            .next()
            .unwrap()
            .starts_with("source,sessions,requests")
    );
    assert!(text.lines().nth(1).unwrap().starts_with("copilot-cli,1,1,"));
}

fn otel_fixture() -> std::path::PathBuf {
    fixtures().join("../otel/claude.jsonl")
}

#[test]
fn import_otel_reports_what_the_export_holds() {
    let home = home();
    let v = json(
        agentlens(&home)
            .args(["import-otel", "--format", "json"])
            .arg(otel_fixture()),
    );
    assert_eq!(v["sessions"], 2);
    assert_eq!(v["requests"], 2);
    assert_eq!(v["skill_invocations"], 1);
    assert_eq!(v["tool_calls"], 2);
    assert_eq!(v["also_in_local_data"], 0);
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("resourceMetrics")
    );
    agentlens(&home)
        .arg("import-otel")
        .arg(otel_fixture())
        .assert()
        .success()
        .stdout(predicate::str::contains("also in local data"));
    agentlens(&home)
        .args(["import-otel", "/no/such/file"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("is not a file"));
}

#[test]
fn otel_flag_adds_measured_skill_attribution_to_the_skills_report() {
    let home = home();
    let v = json(
        agentlens(&home)
            .args([
                "skills",
                "--since",
                "2026-01-01",
                "--format",
                "json",
                "--otel",
            ])
            .arg(otel_fixture()),
    );
    let demo = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "demo")
        .unwrap();
    assert_eq!(demo["attributed"]["requests"], 1);
    assert_eq!(demo["attributed"]["input"], 100);
    assert_eq!(demo["attributed"]["cache_read"], 1000);
    agentlens(&home)
        .args(["skills", "--since", "2026-01-01", "--otel"])
        .arg(otel_fixture())
        .assert()
        .success()
        .stdout(predicate::str::contains("attributed"));
    // Without the flag nothing is attributed and the column is absent.
    agentlens(&home)
        .args(["skills", "--since", "2026-01-01"])
        .assert()
        .success()
        .stdout(predicate::str::contains("attributed").not());
}

#[test]
fn otel_cost_comes_from_the_export_as_measured_cost() {
    let home = tempfile::tempdir().unwrap();
    let v = json(
        agentlens(&home)
            .args([
                "cost",
                "--since",
                "2026-01-01",
                "--format",
                "json",
                "--source",
                "otel",
                "--otel",
            ])
            .arg(otel_fixture()),
    );
    assert!((v["total"]["measured_usd"].as_f64().unwrap() - 0.30).abs() < 1e-9);
    assert_eq!(v["total"]["unpriced_requests"], 0);
}

/// Answers every request with `{"input_tokens": 11}`; returns its URL and a request counter.
fn count_tokens_mock() -> (String, std::sync::Arc<std::sync::atomic::AtomicU64>) {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU64, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let hits = std::sync::Arc::new(AtomicU64::new(0));
    let counter = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut seen = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = s.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&seen).to_string();
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if seen.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            counter.fetch_add(1, Ordering::SeqCst);
            let body = r#"{"input_tokens": 11}"#;
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, hits)
}

#[test]
fn exact_without_a_key_stops_with_a_clear_message() {
    let home = home();
    agentlens(&home)
        .args(["--exact", "skills", "--format", "json"])
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("ANTHROPIC_API_KEY"));
}

#[test]
fn exact_model_needs_exact() {
    let home = home();
    agentlens(&home)
        .args(["--exact-model", "m", "skills"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--exact"));
}

#[test]
fn exact_counts_skills_with_the_api_and_caches_them() {
    let home = home();
    let (url, hits) = count_tokens_mock();
    let run = || {
        json(
            agentlens(&home)
                .env("ANTHROPIC_API_KEY", "test-key")
                .env("ANTHROPIC_BASE_URL", &url)
                .args(["--exact", "--format", "json", "skills"]),
        )
    };
    let first = run();
    let skills = first["skills"].as_array().unwrap();
    let demo = skills.iter().find(|s| s["name"] == "demo").unwrap();
    assert_eq!(demo["baseline"]["tokens"]["measured"], true);
    // The mock counts 11 tokens for the listing; the baseline is that times the requests.
    let requests = demo["baseline"]["requests"].as_u64().unwrap();
    assert!(requests > 0);
    assert_eq!(
        demo["baseline"]["tokens"]["count"].as_u64().unwrap(),
        11 * requests
    );
    let calls = hits.load(std::sync::atomic::Ordering::SeqCst);
    assert!(calls > 0);

    run();
    assert_eq!(
        hits.load(std::sync::atomic::Ordering::SeqCst),
        calls,
        "the second run is answered from the cache"
    );
}

#[test]
fn without_exact_the_counts_are_estimates() {
    let home = home();
    let v = json(agentlens(&home).args(["--format", "json", "skills"]));
    let demo = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "demo")
        .unwrap();
    assert_eq!(demo["baseline"]["tokens"]["measured"], false);
}

// ---- mcp-setup ----

/// A file standing in for `agentlens-mcp`.
fn fake_mcp_binary(dir: &TempDir) -> std::path::PathBuf {
    let path = dir.path().join("agentlens-mcp");
    std::fs::write(&path, "").unwrap();
    path
}

#[test]
fn mcp_setup_shows_what_to_add_and_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let bin = fake_mcp_binary(&home);
    let before: Vec<_> = std::fs::read_dir(home.path()).unwrap().collect();
    agentlens(&home)
        .args(["mcp-setup", "--binary"])
        .arg(&bin)
        .assert()
        .success()
        .stdout(predicates::str::contains("Claude Code"))
        .stdout(predicates::str::contains(
            "claude mcp add --scope user agentlens --",
        ))
        .stdout(predicates::str::contains("\"servers\""))
        .stdout(predicates::str::contains("\"mcpServers\""))
        .stdout(predicates::str::contains("\"mcp\""))
        .stdout(predicates::str::contains("Nothing was changed"));
    assert_eq!(
        std::fs::read_dir(home.path()).unwrap().count(),
        before.len()
    );
}

#[test]
fn mcp_setup_registers_is_idempotent_and_removes() {
    let home = tempfile::tempdir().unwrap();
    let bin = fake_mcp_binary(&home);
    let file = home.path().join(".copilot/mcp-config.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        r#"{"mcpServers":{"other":{"type":"http","url":"u","tools":["*"]}}}"#,
    )
    .unwrap();

    let setup = |extra: &[&str]| {
        let mut cmd = agentlens(&home);
        cmd.args(["mcp-setup", "--client", "copilot-cli", "--yes", "--binary"])
            .arg(&bin)
            .args(extra);
        cmd
    };
    setup(&["--write"])
        .assert()
        .success()
        .stdout(predicates::str::contains("Copilot CLI: added"))
        .stdout(predicates::str::contains("backup:"));
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["agentlens"]["type"], "local");
    assert_eq!(doc["mcpServers"]["other"]["url"], "u");

    setup(&["--write"])
        .assert()
        .success()
        .stdout(predicates::str::contains("nothing changed"));

    setup(&["--remove"])
        .assert()
        .success()
        .stdout(predicates::str::contains("Copilot CLI: removed"));
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("agentlens").is_none());
    assert_eq!(doc["mcpServers"]["other"]["url"], "u");
}

#[test]
fn mcp_setup_leaves_a_file_it_cannot_read_alone_and_says_so() {
    let home = tempfile::tempdir().unwrap();
    let bin = fake_mcp_binary(&home);
    let file = home.path().join(".config/Code/User/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let text = "{\n  // my servers\n  \"servers\": {}\n}\n";
    std::fs::write(&file, text).unwrap();
    agentlens(&home)
        .args(["mcp-setup", "--write", "--yes", "--binary"])
        .arg(&bin)
        .assert()
        .failure()
        .stderr(predicates::str::contains("left untouched"))
        .stderr(predicates::str::contains("could not be changed"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn mcp_setup_asks_before_writing_and_only_touches_found_clients() {
    let home = tempfile::tempdir().unwrap();
    let bin = fake_mcp_binary(&home);
    // Nothing installed: nothing to do.
    agentlens(&home)
        .args(["mcp-setup", "--write", "--yes", "--binary"])
        .arg(&bin)
        .assert()
        .success()
        .stdout(predicates::str::contains("No supported client was found"));
    // A client is there, but there is no terminal to ask in and no --yes.
    std::fs::create_dir_all(home.path().join(".copilot")).unwrap();
    agentlens(&home)
        .args(["mcp-setup", "--write", "--binary"])
        .arg(&bin)
        .assert()
        .failure()
        .stderr(predicates::str::contains("--yes"));
    assert!(!home.path().join(".copilot/mcp-config.json").exists());
}

#[cfg(unix)]
#[test]
fn mcp_setup_registers_claude_code_with_its_own_command() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = fake_mcp_binary(&home);
    // A `claude` that only records how it was called.
    let tools = tempfile::tempdir().unwrap();
    let log = tools.path().join("calls.log");
    let claude = tools.path().join("claude");
    std::fs::write(
        &claude,
        format!("#!/bin/sh\necho \"$@\" >> {}\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap()
    );

    agentlens(&home)
        .env("PATH", &path)
        .args([
            "mcp-setup",
            "--client",
            "claude-code",
            "--write",
            "--yes",
            "--binary",
        ])
        .arg(&bin)
        .assert()
        .success()
        .stdout(predicates::str::contains("Claude Code: registered"));
    agentlens(&home)
        .env("PATH", &path)
        .args(["mcp-setup", "--client", "claude-code", "--remove", "--yes"])
        .assert()
        .success()
        .stdout(predicates::str::contains("Claude Code: removed"));
    let calls = std::fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(
        lines[0],
        format!("mcp add --scope user agentlens -- {}", bin.display())
    );
    assert_eq!(lines[1], "mcp remove --scope user agentlens");
}

// ---- skills used through their files ----

fn home_with_skill_files() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fs::copy(
        fixtures().join("skill_files.jsonl"),
        projects.join("skill_files.jsonl"),
    )
    .unwrap();
    for name in ["demo", "idle"] {
        let d = dir.path().join(format!(".claude/skills/{name}"));
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Does {name} things\n---\nbody"),
        )
        .unwrap();
    }
    dir
}

#[test]
fn a_skill_used_only_through_its_files_is_not_unused() {
    let home = home_with_skill_files();
    // The skills view shows the file uses: two tool calls on the files of `demo`, none on `idle`.
    let v = json(agentlens(&home).args(["skills", "--format", "json"]));
    let skill = |name: &str| {
        v["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap_or_else(|| panic!("{name} missing"))
            .clone()
    };
    assert_eq!(skill("demo")["file_uses"], 2);
    assert_eq!(skill("demo")["invocations"], 0);
    assert_eq!(skill("idle")["file_uses"], 0);
    assert!(
        v["skills"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["name"] != "skills.ts")
    );
    agentlens(&home)
        .arg("skills")
        .assert()
        .success()
        .stdout(predicate::str::contains("file uses"));

    // `unused` lists the idle skill and not the one whose files are in use.
    let u = json(agentlens(&home).args(["unused", "--since", "2026-01-01", "--format", "json"]));
    let names: Vec<&str> = u["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "skill")
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["idle"]);
    // The CSV keeps its columns and adds the count at the end.
    let out = agentlens(&home)
        .args(["skills", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let header = String::from_utf8(out).unwrap();
    assert!(
        header
            .lines()
            .next()
            .unwrap()
            .ends_with(",overhead_measured,file_uses")
    );
}

// ---- advise ----

#[test]
fn advise_lists_what_to_change_in_json_csv_and_a_table() {
    let home = home();
    let v = json(agentlens(&home).args(["advise", "--format", "json"]));
    assert_eq!(v["installed_skills"], 3);
    assert_eq!(
        v["baseline_total"]["measured"], false,
        "descriptions are estimated"
    );
    let findings = v["findings"].as_array().unwrap();
    let unused = findings
        .iter()
        .find(|f| f["kind"] == "unused-skills")
        .expect("an installed skill was never used");
    let names: Vec<&str> = unused["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"unused"), "{names:?}");
    assert!(!names.contains(&"demo"), "demo was loaded");
    assert!(unused["explanation"].as_str().unwrap().len() > 20);
    assert!(unused["items"][0]["tokens"]["measured"].is_boolean());

    let out = agentlens(&home)
        .args(["advise", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(
        text.lines().next().unwrap(),
        "finding,skill,tokens,tokens_measured,requests,detail,rank,saving_tokens,saving_usd,confidence"
    );
    assert!(text.contains("unused-skills,unused,"));
    let unused_row = text
        .lines()
        .find(|l| l.starts_with("unused-skills,unused,"))
        .unwrap();
    assert!(
        unused_row.ends_with(",estimated"),
        "estimated listings give an estimated saving: {unused_row}"
    );

    agentlens(&home)
        .arg("advise")
        .assert()
        .success()
        .stdout(predicate::str::contains("Unused skills"))
        .stdout(predicate::str::contains("What to do:"))
        .stdout(predicate::str::contains("Could save ~"))
        .stdout(predicate::str::contains("ranked by what they could save"))
        .stdout(predicate::str::contains("~ estimated"));
    let ranks: Vec<u64> = findings
        .iter()
        .map(|f| f["rank"].as_u64().unwrap())
        .collect();
    assert_eq!(ranks, (1..=findings.len() as u64).collect::<Vec<_>>());
    assert!(unused["impact"]["saving"]["count"].as_u64().unwrap() > 0);
}

#[test]
fn advise_falls_back_to_the_bundled_prices_when_the_price_file_is_broken() {
    let home = home();
    let file = home.path().join(".config/agentlens/prices.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{ nope").unwrap();
    let out = agentlens(&home)
        .args(["advise", "--format", "json"])
        .assert()
        .success()
        .stderr(predicate::str::contains("warning: cannot load prices"))
        .stderr(predicate::str::contains("prices.json"))
        .stderr(predicate::str::contains("the bundled prices are used"))
        .get_output()
        .stdout
        .clone();
    let v: Value = serde_json::from_slice(&out).expect("valid JSON on stdout");
    assert!(!v["findings"].as_array().unwrap().is_empty());
}

#[test]
fn advise_has_nothing_to_say_without_sessions() {
    let home = tempfile::tempdir().unwrap();
    agentlens(&home)
        .arg("advise")
        .assert()
        .success()
        .stdout(predicate::str::contains("Nothing to suggest"));
}

// ---- typed skill commands ----

#[test]
fn a_skill_the_user_typed_counts_as_a_user_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fs::copy(
        fixtures().join("typed_skill.jsonl"),
        projects.join("typed_skill.jsonl"),
    )
    .unwrap();
    let skill = dir.path().join(".claude/skills/cliff-setup");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: cliff-setup\ndescription: Sets up a changelog\n---\nbody",
    )
    .unwrap();
    let v = json(agentlens(&dir).args(["skills", "--format", "json"]));
    let cliff = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "cliff-setup")
        .expect("cliff-setup");
    assert_eq!(cliff["invocations"], 1);
    assert_eq!(cliff["triggers"]["user"], 1);
    assert_eq!(cliff["triggers"]["model"], 0);
    // Built-in commands such as /statusline and /clear are neither skills nor ignored commands.
    assert!(v["ignored_commands"].as_array().unwrap().is_empty());
}

#[test]
fn rounded_shows_token_counts_in_text_tables_and_keeps_json_exact() {
    let home = home_with_context();
    let file = price_file(&home);
    agentlens(&home)
        .args(["cost", "--rounded", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("2.89 k").and(predicate::str::contains("2,890").not()));
    agentlens(&home)
        .args(["cost", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("2,890").and(predicate::str::contains("2.89 k").not()));
    let v = json(
        agentlens(&home)
            .args(["cost", "--rounded", "--format", "json", "--prices"])
            .arg(&file),
    );
    assert_eq!(v["rows"][0]["cache_write"], 1850);
    agentlens(&home)
        .args(["cost", "--rounded", "--format", "csv", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .stdout(predicate::str::contains("1850").and(predicate::str::contains(" k").not()));
}

/// A home with the context, skills, basic and subagent fixtures: counts above 1,000 in several analyses.
fn home_with_busy_sessions() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in [
        "context.jsonl",
        "skills.jsonl",
        "basic.jsonl",
        "main_with_subagent.jsonl",
        "subagent.jsonl",
    ] {
        fs::copy(fixtures().join(f), projects.join(f)).unwrap();
    }
    dir
}

#[test]
fn rounded_applies_to_compare_flow_advise_and_context_text_only() {
    let home = home_with_busy_sessions();
    // (command, exact text, rounded text)
    let cases = [
        ("compare", "4,441", "4.44 k"),
        ("flow", "1,010", "1.01 k"),
        ("advise", "4,504", "4.50 k"),
        ("context", "1,010", "1.01 k"),
    ];
    for (command, exact, rounded) in cases {
        agentlens(&home)
            .arg(command)
            .assert()
            .success()
            .stdout(predicate::str::contains(exact));
        agentlens(&home)
            .args([command, "--rounded"])
            .assert()
            .success()
            .stdout(predicate::str::contains(rounded).and(predicate::str::contains(exact).not()));
        let plain = json(agentlens(&home).args([command, "--format", "json"]));
        let with_flag = json(agentlens(&home).args([command, "--rounded", "--format", "json"]));
        assert_eq!(plain, with_flag, "{command}: JSON must not change");
    }
}

#[test]
fn version_names_the_commit_of_a_source_build() {
    // The version of `Cargo.toml`, with the commit while it is the placeholder; a released one as it is.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let version = crate::build_version::version(env!("CARGO_PKG_VERSION"), &workspace);
    let home = tempfile::tempdir().unwrap();
    agentlens(&home)
        .arg("--version")
        .assert()
        .success()
        .stdout(format!("agentlens {version}\n"));
}

#[test]
fn the_binary_carries_the_marker_of_the_command_line_tools() {
    // The desktop application recognizes an old copy in ~/.local/bin by it (without running it).
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_agentlens"));
    assert!(agentlens_core::cli_tools::has_marker(bin));
}

#[test]
fn cost_by_session_has_a_row_per_session_and_top_limits_only_the_table() {
    let home = home();
    let file = price_file(&home);
    let v = json(
        agentlens(&home)
            .args(["cost", "--format", "json", "--by", "session", "--prices"])
            .arg(&file),
    );
    let sessions = v["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    for s in sessions {
        assert_eq!(s["project"], "/work/demo");
        assert!(s["peak_context"].as_u64().unwrap() > 0);
        assert_eq!(
            s["commits"], 0,
            "a session without a commit call: 0, from tool calls"
        );
        assert_eq!(s["pull_requests"], 0);
        assert_eq!(s["outcome_measured"], false);
    }
    let csv = agentlens(&home)
        .args(["cost", "--format", "csv", "--by", "session", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(csv.lines().count(), 3);
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with(
                "subagent_share,ai_credits,commits,pull_requests,outcome_measured,usd_per_commit,usd_per_pull_request,outcome_cost_estimated,ended_in_period"
            ),
        "{csv}"
    );
    let table = agentlens(&home)
        .args(["cost", "--by", "session", "--top", "1", "--prices"])
        .arg(&file)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let table = String::from_utf8(table).unwrap();
    assert!(table.contains("subagent share"), "{table}");
    assert!(table.contains("pull requests"), "{table}");
    assert!(
        table.contains("~0"),
        "an estimated count has a tilde: {table}"
    );
    assert!(table.contains("1 more rows"), "{table}");
}

/// The `context` session has requests at 09:00:05, :10 and :30, and here a commit at :40.
#[test]
fn cost_counts_the_requests_of_the_period_and_marks_a_session_that_goes_on() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let text = fs::read_to_string(fixtures().join("context.jsonl")).unwrap();
    let commit = r#"{"sessionId":"ctx1","cwd":"/work/demo","gitBranch":"main","timestamp":"2026-10-02T09:00:40Z","type":"assistant","isSidechain":false,"requestId":"r9","message":{"id":"m9","role":"assistant","model":"claude-test-1","content":[{"type":"tool_use","id":"t9","name":"Bash","input":{"command":"git commit -m \"feat: x\""}}]}}"#;
    fs::write(projects.join("a.jsonl"), format!("{text}{commit}\n")).unwrap();
    let file = price_file(&home);
    let run = |format: &str, by: &str, bounds: &[&str]| {
        let out = agentlens(&home)
            .args(["cost", "--format", format, "--by", by, "--prices"])
            .arg(&file)
            .args(bounds)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        String::from_utf8(out).unwrap()
    };
    let report = |by: &str, bounds: &[&str]| -> Value {
        serde_json::from_str(&run("json", by, bounds)).unwrap()
    };
    const SPLIT: &str = "2026-10-02T09:00:10Z";
    let (before, after) = (["--until", SPLIT], ["--since", SPLIT]);

    for by in ["model", "project", "branch", "issue", "session"] {
        let of = |bounds: &[&str], field: &str| report(by, bounds)["total"][field].clone();
        let (a, b) = (of(&before, "requests"), of(&after, "requests"));
        assert_eq!((a, b), (1.into(), 2.into()), "{by}");
        for field in ["requests", "input", "output", "cache_read", "cache_write"] {
            let n = |bounds: &[&str]| of(bounds, field).as_u64().unwrap();
            assert_eq!(n(&before) + n(&after), n(&[]), "{by} {field}");
        }
        let usd = |bounds: &[&str]| of(bounds, "estimated_usd").as_f64().unwrap();
        assert!((usd(&before) + usd(&after) - usd(&[])).abs() < 1e-9, "{by}");
    }

    // The session goes on after `--until`: it is there with the request before it.
    let open = &report("session", &before)["sessions"][0];
    assert_eq!(open["ended_in_period"], false);
    assert_eq!((&open["requests"], &open["input"]), (&1.into(), &10.into()));
    assert_eq!(open["commits"], 1, "the JSON keeps the whole session");
    let table = run("table", "session", &before);
    assert!(table.contains("ended in period"), "{table}");
    assert!(
        !table.contains("~1 "),
        "no commit of another period: {table}"
    );
    let csv = run("csv", "session", &before);
    let row: Vec<&str> = csv.lines().nth(1).unwrap().split(',').collect();
    assert_eq!((row[4], row[9]), ("", ""), "duration and peak: {csv}");
    assert_eq!(row[20..], ["", "", "", "", "", "", "false"], "{csv}");

    // It ends in the later period: its commit is there, divided into the cost of the whole session.
    let whole = report("project", &[])["rows"][0]["usd_per_commit"].clone();
    let project = &report("project", &after)["rows"][0];
    assert_eq!(project["commits"], 1);
    assert_eq!(project["usd_per_commit"], whole);
    assert!(
        report("project", &before)["rows"][0]
            .get("commits")
            .is_none()
    );
    let table = run("table", "session", &after);
    assert!(!table.contains("ended in period"), "{table}");
    assert!(table.contains("~1 "), "{table}");
}

/// The `basic` session ends at 10:02, the `skills` session at 11:06 on 2026-10-01: one in each hour.
const THIS_HOUR: [&str; 4] = [
    "--since",
    "2026-10-01T10:30:00Z",
    "--until",
    "2026-10-01T11:30:00Z",
];

#[test]
fn trend_compares_the_period_with_the_window_before() {
    let home = home();
    let v = json(
        agentlens(&home)
            .args(["trend", "--format", "json"])
            .args(THIS_HOUR),
    );
    assert_eq!(v["windows"]["normalized"], false);
    assert_eq!(v["windows"]["current"]["sessions"], 1);
    assert_eq!(v["windows"]["against"]["sessions"], 1);
    let sessions = &v["volume"]["sessions"];
    assert_eq!(
        (&sessions["before"], &sessions["after"]),
        (&1.0.into(), &1.0.into())
    );
    assert!(v["volume"]["requests"]["change"].is_number());
    assert!(
        v["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "demo")
    );
}

#[test]
fn trend_table_marks_estimates_and_missing_changes() {
    let home = home();
    let table = agentlens(&home)
        .args(["trend"])
        .args(THIS_HOUR)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let table = String::from_utf8(table).unwrap();
    for needle in ["volume", "cost", "efficiency", "skills", "estimated_usd"] {
        assert!(table.contains(needle), "{needle} missing:\n{table}");
    }
    let est = table.lines().find(|l| l.contains("estimated_usd")).unwrap();
    assert!(est.contains('~'), "{est}");
    assert!(!table.contains("per day"), "{table}");

    // An empty comparison window: the values are there, the change is n/a.
    let table = agentlens(&home)
        .args(["trend", "--against", "2026-08-01..2026-08-02"])
        .args(["--since", "2026-10-01", "--until", "2026-10-02"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let table = String::from_utf8(table).unwrap();
    let sessions = table
        .lines()
        .find(|l| l.contains("volume") && l.contains(" sessions "))
        .unwrap();
    assert!(sessions.contains("n/a"), "{sessions}");
    // 1 day against 1 day is not normalized; a longer period is.
    let table = agentlens(&home)
        .args(["trend", "--against", "2026-08-01..2026-08-02"])
        .args(["--since", "2026-10-01", "--until", "2026-10-05"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8(table).unwrap().contains("per day"));
}

#[test]
fn trend_csv_has_one_row_per_figure() {
    let home = home();
    let out = agentlens(&home)
        .args(["trend", "--format", "csv"])
        .args(THIS_HOUR)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let csv = String::from_utf8(out).unwrap();
    assert!(
        csv.starts_with("group,figure,skill,status,before,after,change,change_pct,measured\n"),
        "{csv}"
    );
    assert!(
        csv.lines()
            .any(|l| l.starts_with("volume,sessions,,,1.000000,1.000000,0.000000"))
    );
    assert!(csv.lines().any(|l| l.starts_with("skills,loads,demo,")));
}

#[test]
fn trend_rejects_a_bad_against_and_overlapping_windows_with_the_message() {
    let home = home();
    for (against, message) in [
        ("2026-09-01", "expected SINCE..UNTIL"),
        ("nonsense..2026-09-01", "--against"),
        ("2026-09-02..2026-09-01", "must be later"),
        ("2026-09-20..2026-10-10", "overlaps"),
    ] {
        agentlens(&home)
            .args(["trend", "--against", against])
            .args(["--since", "2026-10-01", "--until", "2026-10-05"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(message))
            .stderr(predicate::str::contains("panicked").not());
    }
}

#[test]
fn trend_filters_by_source_session_and_keeps_prompts_out() {
    let home = home();
    let none = json(
        agentlens(&home)
            .args(["trend", "--format", "json", "--source", "opencode"])
            .args(THIS_HOUR),
    );
    assert_eq!(none["windows"]["current"]["sessions"], 0);
    let one = json(
        agentlens(&home)
            .args(["trend", "--format", "json", "--session", "basic"])
            .args(["--since", "2026-10-01", "--until", "2026-10-02"]),
    );
    assert_eq!(one["windows"]["current"]["sessions"], 1);
    // Counts, names and numbers only: nothing of the conversation.
    let raw = agentlens(&home)
        .args(["trend", "--format", "json"])
        .args(THIS_HOUR)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let raw = String::from_utf8(raw).unwrap();
    let fixture = fs::read_to_string(fixtures().join("basic.jsonl")).unwrap();
    let prompt = fixture
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| v["message"]["content"].as_str().map(str::to_owned))
        .expect("the fixture has a user prompt");
    assert!(!raw.contains(&prompt), "{raw}");
}

// ---- tips ----

#[test]
fn tips_lists_the_findings_that_pay_most_in_json_csv_and_a_table() {
    let home = home();
    let v = json(agentlens(&home).args(["tips", "--format", "json"]));
    assert_eq!(v["threshold"], 0.005);
    let tips = v["tips"].as_array().unwrap();
    assert!(tips.len() <= 5);
    let ranks: Vec<u64> = tips.iter().map(|t| t["rank"].as_u64().unwrap()).collect();
    assert!(ranks.windows(2).all(|w| w[0] < w[1]), "{ranks:?}");
    for t in tips {
        assert!(t["headline"].as_str().unwrap().len() > 10);
        assert!(t["targets"].as_array().unwrap().len() <= 3);
    }

    let unused = tips
        .iter()
        .find(|t| t["kind"] == "unused-skills")
        .expect("the unused skill is a tip");
    let step = &unused["targets"][0]["steps"][0];
    assert_eq!(unused["targets"][0]["name"], "unused");
    assert_eq!(step["client"], "claude-code");
    // The file keeps the separators of the platform (#577): compare path components.
    assert!(Path::new(step["file"].as_str().unwrap()).ends_with("unused/SKILL.md"));
    assert!(
        step["change"]
            .as_str()
            .unwrap()
            .contains("disable-model-invocation: true")
    );

    let one = json(agentlens(&home).args(["tips", "--limit", "1", "--format", "json"]));
    assert!(one["tips"].as_array().unwrap().len() <= 1);

    let out = agentlens(&home)
        .args(["tips", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(
        String::from_utf8(out).unwrap().lines().next().unwrap(),
        "rank,kind,target,saving_tokens,saving_usd,confidence,step"
    );

    agentlens(&home)
        .arg("tips")
        .assert()
        .success()
        .stdout(predicate::str::contains("step: "))
        .stdout(predicate::str::contains("What to do:"))
        .stdout(predicate::str::contains("Tips are the findings"));
}

#[test]
fn tips_rejects_a_limit_that_is_no_number() {
    let home = home();
    agentlens(&home)
        .args(["tips", "--limit", "many"])
        .assert()
        .failure();
}

#[test]
fn tips_changed_at_checks_the_tips_of_the_window_before_the_date() {
    let home = home();
    let check = [
        "tips",
        "--changed-at",
        "2026-10-03",
        "--until",
        "2026-10-05",
    ];
    let v = json(agentlens(&home).args(check).args(["--format", "json"]));
    assert_eq!(v["windows"]["current"]["since"], "2026-10-03T00:00:00Z");
    assert_eq!(v["windows"]["against"]["since"], "2026-10-01T00:00:00Z");
    let checks = v["checks"].as_array().unwrap();
    assert!(!checks.is_empty());
    for c in checks {
        assert!(
            ["improved", "unchanged", "worse", "too-little-data"]
                .contains(&c["verdict"].as_str().unwrap())
        );
    }

    let out = agentlens(&home)
        .args(check)
        .args(["--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let csv = String::from_utf8(out).unwrap();
    assert!(
        csv.starts_with(
            "rank,kind,verdict,target,status,unit,before_per_1k,after_per_1k,change_pct\n"
        ),
        "{csv}"
    );
    assert!(
        csv.lines().any(|l| l.contains(",unused,open,tokens,")),
        "{csv}"
    );

    let out = agentlens(&home)
        .args(check)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let table = String::from_utf8(out).unwrap();
    assert!(table.contains("per 1,000 requests:"), "{table}");
    assert!(table.contains("Targets: 0 of 1 resolved"), "{table}");
}

#[test]
fn tips_changed_at_in_the_future_is_an_error_and_since_is_ignored() {
    let home = home();
    agentlens(&home)
        .args(["tips", "--changed-at", "2999-01-01"])
        .assert()
        .failure()
        .stderr(predicates::str::contains("in the future"));
    agentlens(&home)
        .args([
            "tips",
            "--changed-at",
            "2026-10-03",
            "--until",
            "2026-10-05",
        ])
        .args(["--since", "2026-01-01"])
        .assert()
        .success()
        .stderr(predicates::str::contains("since is ignored"));
}

/// A home with one session `main` that has a forked skill, a nested run and one run without a
/// meta file, and the session `basic`.
fn home_with_runs() -> TempDir {
    let dir = home();
    let main = dir.path().join(".claude/projects/-work-demo/main");
    fs::create_dir_all(main.join("subagents")).unwrap();
    fs::copy(
        fixtures().join("main_with_subagent.jsonl"),
        dir.path().join(".claude/projects/-work-demo/main.jsonl"),
    )
    .unwrap();
    for (name, meta) in [
        ("agent-parent-1", Some("agent_depth1")),
        ("agent-a2", Some("agent_depth2")),
        ("agent-a3", Some("agent_forked_skill")),
        ("agent-a5", None),
    ] {
        fs::copy(
            fixtures().join("subagent.jsonl"),
            main.join(format!("subagents/{name}.jsonl")),
        )
        .unwrap();
        if let Some(meta) = meta {
            fs::copy(
                fixtures().join(format!("{meta}.meta.json")),
                main.join(format!("subagents/{name}.meta.json")),
            )
            .unwrap();
        }
    }
    dir
}

#[test]
fn flow_calls_prints_the_call_tree_of_one_session() {
    let home = home_with_runs();
    let v = json(agentlens(&home).args([
        "flow",
        "--section",
        "calls",
        "--session",
        "main",
        "--format",
        "json",
    ]));
    let root = &v["call_tree"]["root"];
    assert_eq!(root["kind"], "main");
    let kids = root["children"].as_array().unwrap();
    let runs = || kids.iter().filter(|k| k["agent_id"].is_string());
    assert_eq!(runs().count(), 3, "{v}");
    assert!(kids.iter().any(|k| k["kind"] == "forked-skill"));
    // The detail nodes: the main agent's call under the root, a subagent's under its node.
    assert!(
        kids.iter()
            .any(|k| k["kind"] == "tool-calls" && k["name"] == "Task" && k["count"] == 1)
    );
    assert!(runs().all(|k| {
        k["children"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "tool-calls" && c["name"] == "Grep")
    }));
    assert!(v["call_tree"]["thinned_from"].is_null());
    assert!(kids.iter().any(|k| k["linked"] == false));
    assert!(v.get("growth").is_none());

    agentlens(&home)
        .args(["flow", "--section", "calls", "--session", "main"])
        .assert()
        .success()
        .stdout(predicate::str::contains("forked-skill review"))
        .stdout(predicate::str::contains("Grep x1"))
        .stdout(predicate::str::contains("linked: false"));
}

#[test]
fn flow_calls_over_a_period_prints_the_edges() {
    let home = home_with_runs();
    let v = json(agentlens(&home).args(["flow", "--section", "calls", "--format", "json"]));
    let edges = v["calls"]["edges"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["from"] == "main" && e["linked"] == true)
    );
    assert!(
        edges
            .iter()
            .any(|e| e["from"] == "main" && e["linked"] == false)
    );
    assert!(edges.iter().any(|e| e["to"] == "review"));
    assert!(v.get("growth").is_none());
    let all = json(agentlens(&home).args(["flow", "--format", "json"]));
    assert_eq!(all["calls"], v["calls"]);

    agentlens(&home)
        .args(["flow", "--section", "calls"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Call graph"))
        .stdout(predicate::str::contains("review"));
    agentlens(&home)
        .args(["flow", "--section", "calls", "--format", "csv"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("from,to,linked,runs,sessions,"));
    agentlens(&home)
        .args(["flow", "--format", "csv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("calls"));
}

#[test]
fn flow_calls_with_a_session_needs_a_known_one() {
    let home = home_with_runs();
    agentlens(&home)
        .args(["flow", "--section", "calls", "--session", "nope"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found"));
    agentlens(&home)
        .args([
            "flow",
            "--section",
            "calls",
            "--session",
            "main",
            "--format",
            "csv",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--format json"));
}

/// Writes resource samples into `home` and returns the state directory of poimen: two of the
/// session `skills` (one of them with a command line that has arguments) and one that fits no
/// session.
fn poimen(home: &TempDir) -> std::path::PathBuf {
    let dir = home.path().join("state");
    fs::create_dir_all(&dir).unwrap();
    let line = |second: u64, session: &str, bytes: u64| {
        format!(
            "{{\"v\":1,\"at_ms\":{},\"terminal_id\":\"t\",\"session_id\":\"{session}\",\
             \"memory_bytes\":{bytes},\"memory_kind\":\"pss\",\"cpu_percent\":50,\"processes\":[\
             {{\"command\":\"demo-build --demo-flag\",\"memory_bytes\":{bytes},\
             \"memory_kind\":\"pss\",\"cpu_percent\":40}}]}}\n",
            1_790_000_000_000 + second * 1000,
        )
    };
    fs::write(
        dir.join("resources.jsonl"),
        [
            line(10, "skills", 524_288_000),
            line(20, "skills", 1024),
            line(30, "no-such-session", 1),
        ]
        .concat(),
    )
    .unwrap();
    dir
}

#[test]
fn resources_reports_the_use_by_project() {
    let home = home();
    let state = poimen(&home);
    let run = |format: &str| {
        let out = agentlens(&home)
            .env("POIMEN_STATE_DIR", &state)
            .args(["resources", "--by", "project", "--format", format])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        String::from_utf8(out).unwrap()
    };

    let report: Value = serde_json::from_str(&run("json")).unwrap();
    let ctx = agentlens_core::api::Context {
        env: agentlens_core::env::Env::for_home(home.path())
            .with_var("POIMEN_STATE_DIR", state.to_string_lossy()),
        registry: agentlens_core::adapters::default_registry(),
    };
    let expected = agentlens_core::api::resources(&ctx, &Default::default(), "project", 25)
        .unwrap()
        .data;
    assert_eq!(report, serde_json::to_value(&expected).unwrap());
    assert_eq!(report["sessions_with_data"], 1);
    assert_eq!(report["commands"][0]["command"], "demo-build");

    let csv = run("csv");
    let mut lines = csv.lines();
    let header = lines.next().unwrap();
    assert!(header.starts_with("key,sessions,sessions_with_data,peak_memory_bytes"));
    // One table: every line has the columns of the header, and there is a line per group.
    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), expected.rows.len(), "{csv}");
    let columns = header.split(',').count();
    assert!(
        rows.iter().all(|r| r.split(',').count() == columns),
        "{csv}"
    );

    let table = run("table");
    for text in [
        "500.0 MiB (pss)",
        "~10.0s",
        "Commands with the highest peak memory",
        "demo-build",
    ] {
        assert!(table.contains(text), "{text}: {table}");
    }
    assert!(!table.contains("--demo-flag"), "{table}");
}

#[test]
fn resources_takes_the_filters_and_shows_missing_data_as_n_a() {
    let home = home();
    let state = poimen(&home);
    let run = |args: &[&str]| {
        let mut cmd = agentlens(&home);
        cmd.env("POIMEN_STATE_DIR", &state)
            .arg("resources")
            .args(args);
        cmd
    };
    let all = json(&mut run(&["--format", "json"]));
    assert_eq!(all["sessions"], 2);
    assert_eq!(all["rows"][1]["key"], "basic");
    run(&[])
        .assert()
        .success()
        .stdout(predicate::str::contains("n/a"))
        .stderr(predicate::str::contains("warnings while reading"));
    run(&["--top", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("1 more rows"));
    let one = json(&mut run(&["--session", "basic", "--format", "json"]));
    assert_eq!(
        (&one["sessions"], &one["sessions_with_data"]),
        (&1.into(), &0.into())
    );
    for none in [
        ["--since", "2100-01-01"],
        ["--source", "opencode"],
        ["--project", "/no/such"],
    ] {
        let v = json(run(&none).args(["--format", "json"]));
        assert_eq!(v["sessions"], 0, "{none:?}");
    }
    run(&["--by", "model"]).assert().failure();
}

#[test]
fn resources_without_the_poimen_file_says_so_and_succeeds() {
    let home = home();
    let state = home.path().join("nothing-here");
    let run = |format: &str| {
        agentlens(&home)
            .env("POIMEN_STATE_DIR", &state)
            .args(["resources", "--format", format])
            .assert()
            .success()
    };
    run("table").stdout(predicate::str::contains("No resource data was found"));
    let out = run("json").stderr(predicate::str::contains("No resource data was found"));
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["sessions_with_data"], 0);
    assert!(v["rows"][0]["peak_memory"].is_null());
    run("csv").stderr(predicate::str::contains("No resource data was found"));
}

/// The `skills` session loads `demo` at 11:00:01; here it goes on with two requests.
#[test]
fn unused_leaves_out_a_skill_that_a_request_of_the_period_still_carries() {
    let home = home();
    let request = |second: u32| {
        serde_json::json!({"sessionId": "s1", "cwd": "/work/demo", "gitBranch": "feat/demo",
            "timestamp": format!("2026-10-01T12:00:{second:02}Z"), "type": "assistant",
            "requestId": format!("late{second}"), "message": {"id": format!("late{second}"),
            "role": "assistant", "model": "claude-test-1", "content": [{"type": "text", "text": "ok"}],
            "usage": {"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 300,
                "cache_creation_input_tokens": 0}}})
    };
    let file = home.path().join(".claude/projects/-work-demo/skills.jsonl");
    let mut text = fs::read_to_string(&file).unwrap();
    for second in [1, 2] {
        text.push_str(&format!("{}\n", request(second)));
    }
    fs::write(&file, text).unwrap();
    let run = |args: &[&str]| {
        let out = agentlens(&home)
            .args(["unused", "--since", "2026-10-01T12:00:00Z"])
            .args(args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        String::from_utf8(out).unwrap()
    };
    let names = |args: &[&str]| -> Vec<String> {
        let v: Value = serde_json::from_str(&run(args)).unwrap();
        let items = v["items"].as_array().unwrap();
        let mut names: Vec<_> = items
            .iter()
            .map(|i| i["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&["--format", "json"]), ["unused"]);
    assert_eq!(
        names(&["--format", "json", "--all"]),
        ["demo", "orch", "unused"]
    );
    assert!(!run(&[]).contains("demo"));
    let table = run(&["--all"]);
    assert!(table.contains("0 (carried)"), "{table}");
    let csv = run(&["--format", "csv", "--all"]);
    let row = csv.lines().find(|l| l.contains(",demo,")).unwrap();
    assert!(row.ends_with(",true"), "{csv}");
}
