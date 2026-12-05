//! The run an event names (`Event.agent_id`) is always an `AgentRun` of the same session, over the
//! fixtures of every adapter read through the registry.

mod support;

use std::collections::HashSet;
use std::path::Path;

use agentlens_core::adapter::SessionFilter;
use agentlens_core::adapters::registry_with_otel;
use agentlens_core::model::{EventKind, SessionEvents};
use rusqlite::Connection;
use support::TempHome;

const SLUG: &str = ".claude/projects/-work-demo";

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(rel: &str) -> String {
    std::fs::read_to_string(fixture_dir().join(rel)).unwrap()
}

/// Every `.jsonl` file of a fixture directory, by file stem.
fn jsonl_fixtures(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixture_dir().join(dir))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            name.strip_suffix(".jsonl").map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

/// A home with the fixtures of every local adapter, the Claude Code sessions with all kinds of
/// subagent transcripts (with a meta file of each kind, without one, in a workflow).
fn home() -> TempHome {
    let home = TempHome::new();

    for name in jsonl_fixtures("claude_code") {
        home.copy_fixture(
            &format!("claude_code/{name}.jsonl"),
            &format!("{SLUG}/{name}.jsonl"),
        );
    }
    let subs = [
        ("agent-a1", Some("agent_depth1")),
        ("agent-a2", Some("agent_depth2")),
        ("agent-f1", Some("agent_forked_skill")),
        ("agent-o1", Some("agent_old")),
        ("agent-n1", None),
        ("workflows/run-1/agent-w1", Some("workflow_subagent")),
    ];
    for (path, meta) in subs {
        home.copy_fixture(
            "claude_code/subagent.jsonl",
            &format!("{SLUG}/main_with_subagent/subagents/{path}.jsonl"),
        );
        if let Some(meta) = meta {
            home.copy_fixture(
                &format!("claude_code/{meta}.meta.json"),
                &format!("{SLUG}/main_with_subagent/subagents/{path}.meta.json"),
            );
        }
    }
    home.copy_fixture(
        "claude_code/subagent_skill.jsonl",
        &format!("{SLUG}/skills/subagents/agent-s1.jsonl"),
    );

    for (n, name) in jsonl_fixtures("copilot_cli").into_iter().enumerate() {
        home.copy_fixture(
            &format!("copilot_cli/{name}.jsonl"),
            &format!(".copilot/session-state/cp-{}/events.jsonl", n + 1),
        );
    }
    let store = home.path().join(".copilot/session-store.db");
    let conn = Connection::open(store).unwrap();
    conn.execute_batch(
        "CREATE TABLE assistant_usage_events (
           id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, turn_index INTEGER,
           agent_id TEXT, parent_tool_call_id TEXT, model TEXT NOT NULL,
           input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER,
           cache_write_tokens INTEGER, reasoning_tokens INTEGER, total_nano_aiu INTEGER,
           request_multiplier REAL, initiator TEXT, created_at TEXT);
         INSERT INTO assistant_usage_events
           (session_id, turn_index, agent_id, parent_tool_call_id, model, input_tokens,
            output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens,
            request_multiplier, initiator, created_at)
         VALUES
           ('cp-4', 0, NULL, NULL, 'model-a', 1000, 50, 600, 100, 5, 1.0, 'user', '2026-07-15T04:00:02.000Z'),
           ('cp-4', 0, 'explore-1', 'c3', 'model-b', 400, 30, 0, 0, 0, 1.0, 'agent', '2026-07-15T04:00:07.500Z'),
           ('cp-4', 0, 'gone-1', 'not-a-run', 'model-b', 40, 3, 0, 0, 0, 1.0, 'agent', '2026-07-15T04:00:08.500Z');",
    )
    .unwrap();
    drop(conn);

    let db = home.path().join(".local/share/opencode/opencode.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let conn = Connection::open(db).unwrap();
    conn.execute_batch(&fixture("opencode/schema.sql")).unwrap();
    conn.execute_batch(&fixture("opencode/session.sql"))
        .unwrap();
    drop(conn);

    let user = ".config/Code/User/workspaceStorage/hash1";
    home.write(
        &format!("{user}/workspace.json"),
        r#"{"folder":"file:///work/demo"}"#,
    );
    for name in ["session.json", "session.jsonl"] {
        home.copy_fixture(
            &format!("vscode_copilot/{name}"),
            &format!("{user}/chatSessions/{name}"),
        );
    }
    home
}

fn sessions(home: &TempHome) -> Vec<SessionEvents> {
    let otel = jsonl_fixtures("otel")
        .into_iter()
        .map(|n| fixture_dir().join(format!("otel/{n}.jsonl")))
        .collect();
    let registry = registry_with_otel(otel);
    let env = home.env();
    registry
        .sessions(&env, &SessionFilter::default(), &[])
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn every_run_an_event_names_is_an_agent_run_of_the_same_session() {
    let home = home();
    let all = sessions(&home);
    let mut named = 0;
    let mut sources = HashSet::new();
    for se in &all {
        let runs: HashSet<&str> = se
            .events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::AgentRun { agent_id, .. } => {
                    assert_eq!(e.agent_id, None, "an AgentRun names no run itself");
                    Some(agent_id.as_str())
                }
                _ => None,
            })
            .collect();
        for e in &se.events {
            if let Some(id) = &e.agent_id {
                assert!(
                    runs.contains(id.as_str()),
                    "{} {}: {id} is not a run of the session ({:?})",
                    se.session.source.id(),
                    se.session.id,
                    e.kind
                );
                named += 1;
                sources.insert(se.session.source);
            }
        }
    }
    // The fixtures do tie events to runs, so the check above is not empty.
    assert!(named > 10, "{named}");
    assert!(sources.len() >= 3, "{sources:?}");
}
