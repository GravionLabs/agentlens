//! The shape of what AgentLens prints is a contract: the CLI's `--format json`, the results of the MCP
//! tools and the commands of the application all serialize these reports. A field that is renamed,
//! removed or retyped changes all three, so every analysis has a snapshot here.
//!
//! **When one of these snapshots changes, that is a decision, not a chore.** Review the diff and say in
//! the pull request whether it is compatible (a field was added) or breaking (a field was renamed,
//! removed or changed its type). A breaking change raises `report::SCHEMA_VERSION`, is named in the
//! changelog and updates `src/app/core/types.ts` and the samples of the application
//! (`UPDATE_SAMPLES=1 cargo test -p agentlens-app`). Accept a new snapshot with
//! `INSTA_UPDATE=always cargo test -p agentlens-core --test it output_contract::`.
//!
//! The snapshots hold unix paths, so the test runs on unix only.
#![cfg(unix)]

use crate::support::TempHome;
use agentlens_core::adapters::default_registry;
use agentlens_core::api::{self, Context, Filters};
use agentlens_core::report::SCHEMA_VERSION;
use serde::Serialize;

/// A home with the sessions and skills that make every analysis produce something.
fn setup() -> (TempHome, Context) {
    let home = TempHome::new();
    // A Claude Code session with context items, one in which skill folders are used, one with a typed
    // skill command, one with a retry loop, three that carried their context on (one opened by a /clear,
    // one compacted twice, one near the limit), one with a pause longer than the cache lifetime, and a Copilot CLI session with its store.
    home.copy_fixture(
        "claude_code/context.jsonl",
        ".claude/projects/-work-demo/context.jsonl",
    );
    home.copy_fixture(
        "claude_code/skill_files.jsonl",
        ".claude/projects/-work-demo/skill_files.jsonl",
    );
    home.copy_fixture(
        "claude_code/typed_skill.jsonl",
        ".claude/projects/-work-demo/typed_skill.jsonl",
    );
    home.copy_fixture(
        "claude_code/retry_loop.jsonl",
        ".claude/projects/-work-demo/retry_loop.jsonl",
    );
    // The typed-command session runs `/cliff-setup` a second time in the same context (a SkillQuality
    // signal: a repeat load). Appended here so that no other fixture or test changes.
    {
        use std::io::Write;
        let line = |ts: &str, content: &str| {
            serde_json::json!({"sessionId":"typed_skill","cwd":"/work/demo","gitBranch":"main","timestamp":ts,
                "type":"user","message":{"role":"user","content":content}})
            .to_string()
        };
        let meta = serde_json::json!({"sessionId":"typed_skill","cwd":"/work/demo","gitBranch":"main",
            "timestamp":"2026-10-02T11:03:00Z","type":"user","isMeta":true,
            "message":{"role":"user","content":[{"type":"text","text":
            "Base directory for this skill: /home/u/.claude/skills/cliff-setup\n\nbody body body"}]}})
        .to_string();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(
                home.path()
                    .join(".claude/projects/-work-demo/typed_skill.jsonl"),
            )
            .unwrap();
        writeln!(
            file,
            "{}\n{meta}",
            line(
                "2026-10-02T11:03:00Z",
                "<command-message>cliff-setup</command-message>\n<command-name>/cliff-setup</command-name>\n<command-args>0.9</command-args>"
            )
        )
        .unwrap();
    }
    for fixture in [
        "clear_at_start",
        "two_compactions",
        "near_limit",
        "cache_expiry",
    ] {
        home.copy_fixture(
            &format!("claude_code/{fixture}.jsonl"),
            &format!(".claude/projects/-work-demo/{fixture}.jsonl"),
        );
    }
    home.copy_fixture(
        "copilot_cli/with_store.jsonl",
        ".copilot/session-state/cp-1/events.jsonl",
    );
    for name in ["demo", "idle", "cliff-setup"] {
        home.write(
            &format!(".claude/skills/{name}/SKILL.md"),
            format!(
                "---\nname: {name}\ndescription: Does {name} things\n---\n{}",
                "body ".repeat(60)
            ),
        );
    }
    // The made-up model of the fixtures has no bundled context window; the user file gives it one
    // and no price, so that the session near the limit is flagged and the model stays unpriced.
    home.write(
        ".config/agentlens/prices.json",
        r#"{"claude-test": {"context_window": 200000}}"#,
    );
    home.write(
        ".claude/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews code\n---\nbody",
    );
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    (home, ctx)
}

/// Fixed period, so that nothing depends on today's date.
fn all() -> Filters {
    Filters {
        since: Some("2026-01-01".into()),
        tz: Some("UTC".into()),
        ..Filters::default()
    }
}

fn claude() -> Filters {
    Filters {
        sources: vec!["claude-code".into()],
        ..all()
    }
}

/// Pretty JSON with the temporary home replaced, as the CLI would print it. Every snapshot carries the
/// schema version of its envelope, so raising `SCHEMA_VERSION` has to be accepted in all of them.
fn text<T: Serialize>(home: &TempHome, value: &T) -> String {
    let json = serde_json::to_string_pretty(value).unwrap();
    assert!(
        json.contains(&format!("\"schema_version\": {SCHEMA_VERSION},")),
        "the answer says which version of the layout it has"
    );
    // Paths may come back canonicalized (macOS resolves the temp dir through `/private`), so replace both spellings.
    let canonical = home
        .path()
        .canonicalize()
        .unwrap_or_else(|_| home.path().to_path_buf());
    json.replace(&canonical.display().to_string(), "/home/user")
        .replace(&home.path().display().to_string(), "/home/user")
}

/// The fields that only exist when a model was priced as another version, which the sessions of
/// [`setup`] are with an entry for `claude-test` (their model is `claude-test-1`).
#[test]
fn the_json_of_a_cost_priced_as_another_version_keeps_its_shape() {
    let (home, ctx) = setup();
    home.write(
        ".config/agentlens/prices.json",
        r#"{"claude-test": {"input": 1, "output": 2}}"#,
    );
    insta::with_settings!({
        description => "A change here changes the CLI JSON, the MCP results and the application: review it as a decision about compatibility (see the top of tests/it/output_contract.rs).",
        omit_expression => true,
    }, {
        insta::assert_snapshot!(
            "cost_priced_as",
            text(&home, &api::cost(&ctx, &claude(), "session", None, &[]).unwrap())
        );
    });
}

#[test]
fn the_json_of_every_analysis_keeps_its_shape() {
    let (home, ctx) = setup();
    let snap = |name: &str, body: String| {
        insta::with_settings!({
            description => "A change here changes the CLI JSON, the MCP results and the application: review it as a decision about compatibility (see the top of tests/it/output_contract.rs).",
            omit_expression => true,
        }, {
            insta::assert_snapshot!(name, body);
        });
    };
    snap(
        "sources",
        text(&home, &api::overview(&ctx, &all()).unwrap()),
    );
    snap("skills", text(&home, &api::skills(&ctx, &all()).unwrap()));
    snap("advice", text(&home, &api::advice(&ctx, &all()).unwrap()));
    snap("tips", text(&home, &api::tips(&ctx, &all(), 5).unwrap()));
    snap(
        "tips_check",
        text(
            &home,
            // Fixed windows (2026-10-01..03 and 2026-10-03..05), so that nothing depends on today's date.
            &api::tips_check(
                &ctx,
                &Filters {
                    until: Some("2026-10-05".into()),
                    tz: Some("UTC".into()),
                    ..Filters::default()
                },
                "2026-10-03",
                5,
            )
            .unwrap(),
        ),
    );
    snap("context", text(&home, &api::context(&ctx, &all()).unwrap()));
    snap("unused", text(&home, &api::unused(&ctx, &all()).unwrap()));
    snap("flow", text(&home, &api::flow(&ctx, &all()).unwrap()));
    snap(
        "cost",
        text(&home, &api::cost(&ctx, &all(), "model", None, &[]).unwrap()),
    );
    snap(
        "cost_by_session",
        text(
            &home,
            &api::cost(&ctx, &all(), "session", None, &[]).unwrap(),
        ),
    );
    snap(
        "cost_by_project",
        text(
            &home,
            &api::cost(&ctx, &all(), "project", None, &[]).unwrap(),
        ),
    );
    // Fixed bounds, so that the days do not depend on today's date.
    snap(
        "cost_by_day",
        text(
            &home,
            &api::cost(
                &ctx,
                &Filters {
                    since: Some("2026-10-01".into()),
                    until: Some("2026-10-04".into()),
                    tz: Some("UTC".into()),
                    ..Filters::default()
                },
                "day",
                None,
                &[],
            )
            .unwrap(),
        ),
    );
    snap(
        "cost_what_if",
        text(
            &home,
            &api::cost(&ctx, &all(), "project", Some("claude-haiku-4-5"), &[]).unwrap(),
        ),
    );
    snap(
        "cost_without",
        text(
            &home,
            &api::cost(
                &ctx,
                &all(),
                "model",
                Some("claude-haiku-4-5"),
                &[
                    "skill:demo".to_owned(),
                    "agent:reviewer".to_owned(),
                    "mcp-server:claude.ai Claude Docs".to_owned(),
                    "skill:no-such-skill".to_owned(),
                ],
            )
            .unwrap(),
        ),
    );
    snap(
        "efficiency",
        text(&home, &api::efficiency(&ctx, &all(), "source").unwrap()),
    );
    snap("compare", text(&home, &api::compare(&ctx, &all()).unwrap()));
    snap(
        "trend",
        text(
            &home,
            // Fixed windows of different length (14 and 30 days), so that the snapshot shows
            // the per-day values and nothing depends on today's date.
            &api::trend(
                &ctx,
                &Filters {
                    since: Some("2026-10-01".into()),
                    until: Some("2026-10-15".into()),
                    tz: Some("UTC".into()),
                    ..Filters::default()
                },
                Some((
                    "2026-07-01T00:00:00Z".parse().unwrap(),
                    "2026-07-31T00:00:00Z".parse().unwrap(),
                )),
            )
            .unwrap(),
        ),
    );
    snap(
        "sessions",
        text(&home, &api::sessions(&ctx, &all()).unwrap()),
    );
    snap(
        "timeline",
        text(
            &home,
            &api::timeline(&ctx, &claude(), "claude-code", "context").unwrap(),
        ),
    );
}

/// The usage events of a workflow subagent carry `agent`, and the event names its run in `agent_id`.
/// Both are compatible changes (a field was added): `agent` is null when the client says nothing
/// about the agent, and `agent_id` is left out for an event of the main session.
#[test]
fn a_workflow_subagent_shows_its_agent_in_the_usage_events() {
    use agentlens_core::adapter::{Adapter, SessionFilter};
    use agentlens_core::adapters::claude_code::ClaudeCodeAdapter;
    use agentlens_core::model::EventKind;

    let home = TempHome::new();
    let slug = ".claude/projects/-work-demo";
    home.copy_fixture(
        "claude_code/main_with_subagent.jsonl",
        &format!("{slug}/main.jsonl"),
    );
    home.copy_fixture(
        "claude_code/subagent.jsonl",
        &format!("{slug}/main/subagents/workflows/run-1/agent-w1.jsonl"),
    );
    home.copy_fixture(
        "claude_code/workflow_subagent.meta.json",
        &format!("{slug}/main/subagents/workflows/run-1/agent-w1.meta.json"),
    );
    let env = home.env();
    let se = ClaudeCodeAdapter
        .sessions(&env, &SessionFilter::default())
        .map(|r| r.unwrap())
        .next()
        .unwrap();
    let usages: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Usage(u) => Some((e, u)),
            _ => None,
        })
        .map(|(e, u)| {
            let mut v = serde_json::json!({ "subagent": u.subagent, "agent": u.agent });
            // As the event serializes it: absent for the main session.
            if let Some(id) = serde_json::to_value(e).unwrap().get("agent_id") {
                v["agent_id"] = id.clone();
            }
            v
        })
        .collect();
    let body = serde_json::to_string_pretty(&usages).unwrap();
    insta::with_settings!({
        description => "The agent field of a workflow subagent's usage events and the run the event names (compatible: fields were added).",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("usage_workflow_subagent", body);
    });
}

/// `flow` gains `calls`: a compatible change (a field was added). Its snapshot is the call graph
/// over the home with subagents of the call tree.
#[test]
fn the_call_graph_keeps_its_shape() {
    let home = TempHome::new();
    let slug = ".claude/projects/-work-demo";
    home.copy_fixture(
        "claude_code/main_with_subagent.jsonl",
        &format!("{slug}/main.jsonl"),
    );
    for (path, meta) in [
        ("agent-parent-1", Some("agent_depth1")),
        ("agent-a2", Some("agent_depth2")),
        ("agent-a3", Some("agent_forked_skill")),
        ("agent-a4", Some("agent_old")),
        ("agent-a5", None),
        ("workflows/run-1/agent-w1", Some("workflow_subagent")),
    ] {
        home.copy_fixture(
            "claude_code/subagent.jsonl",
            &format!("{slug}/main/subagents/{path}.jsonl"),
        );
        if let Some(meta) = meta {
            home.copy_fixture(
                &format!("claude_code/{meta}.meta.json"),
                &format!("{slug}/main/subagents/{path}.meta.json"),
            );
        }
    }
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    let answer = api::flow(&ctx, &Filters::default()).unwrap();
    insta::with_settings!({
        description => "flow.calls (compatible: a field was added). A change here changes the CLI JSON, the MCP tool and the application.",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("flow_calls", text(&home, &answer));
    });
    let edges = &answer.data.calls.edges;
    assert!(edges.iter().any(|e| e.from == "main" && e.linked));
    assert!(edges.iter().any(|e| e.from == "main" && !e.linked));
    assert!(edges.iter().any(|e| e.to == "review"));
}

/// Over the fixtures of all sources each one that has runs contributes its edges, per source and as
/// a sum, and VS Code Copilot contributes none. The cost of the edges into a role is that role's row
/// of `efficiency --section roles`.
#[test]
fn the_call_graph_aggregates_the_runs_of_every_source() {
    use agentlens_core::adapters::registry_with_otel;
    use rusqlite::Connection;

    let home = TempHome::new();
    let slug = ".claude/projects/-work-demo";
    home.copy_fixture(
        "claude_code/main_with_subagent.jsonl",
        &format!("{slug}/main.jsonl"),
    );
    home.copy_fixture(
        "claude_code/subagent.jsonl",
        &format!("{slug}/main/subagents/agent-parent-1.jsonl"),
    );
    home.copy_fixture(
        "claude_code/agent_depth1.meta.json",
        &format!("{slug}/main/subagents/agent-parent-1.meta.json"),
    );
    home.copy_fixture(
        "copilot_cli/with_store.jsonl",
        ".copilot/session-state/cp-1/events.jsonl",
    );
    home.copy_fixture(
        "vscode_copilot/session.json",
        ".config/Code/User/workspaceStorage/ws1/chatSessions/vs-1.json",
    );
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let db = home.path().join(".local/share/opencode/opencode.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let conn = Connection::open(&db).unwrap();
    for name in ["schema.sql", "session.sql"] {
        conn.execute_batch(&std::fs::read_to_string(fixtures.join("opencode").join(name)).unwrap())
            .unwrap();
    }
    drop(conn);
    let ctx = Context {
        env: home.env(),
        registry: registry_with_otel(vec![fixtures.join("otel/copilot_cli.jsonl")]),
    };
    let edges = |sources: &[&str]| {
        let filters = Filters {
            sources: sources.iter().map(|s| s.to_string()).collect(),
            ..all()
        };
        api::flow(&ctx, &filters).unwrap().data.calls.edges
    };
    for source in ["claude-code", "opencode", "copilot-cli", "otel"] {
        let found = edges(&[source]);
        assert!(!found.is_empty(), "{source} contributes edges");
        assert!(found.iter().all(|e| e.runs > 0));
    }
    assert!(
        edges(&["vscode-copilot"]).is_empty(),
        "VS Code Copilot has no runs"
    );
    let every = edges(&[]);
    // An OpenTelemetry export of a Copilot CLI session merges into the local copy of that session,
    // so the sources do not simply add up; none of them is lost.
    let total =
        |e: &[agentlens_core::analyzers::calls::CallEdge]| e.iter().map(|e| e.runs).sum::<u64>();
    for source in ["claude-code", "opencode", "copilot-cli", "otel"] {
        assert!(total(&every) >= total(&edges(&[source])), "{source}");
    }
    // The edges into a role cost what the role's row in the roles table costs.
    let roles = api::efficiency(&ctx, &all(), "session").unwrap().data.roles;
    let mut compared = 0;
    for row in roles
        .iter()
        .filter(|r| every.iter().any(|e| e.to == r.role))
    {
        let into: f64 = every
            .iter()
            .filter(|e| e.to == row.role)
            .map(|e| e.usd_measured + e.usd_estimated)
            .sum();
        let usd = row.usd.unwrap_or(0.0);
        assert!((into - usd).abs() < 1e-9, "{}: {into} vs {usd}", row.role);
        compared += 1;
    }
    assert!(compared > 0);
}

/// The call tree is a new analysis: a compatible change (an analysis was added). Its home holds a
/// session with every kind of run: depth one and two (the second names the first), a forked skill, an
/// old meta file, a run without a meta file and a workflow run with its subagent.
#[test]
fn the_call_tree_keeps_its_shape() {
    let home = TempHome::new();
    let slug = ".claude/projects/-work-demo";
    home.copy_fixture(
        "claude_code/main_with_subagent.jsonl",
        &format!("{slug}/main.jsonl"),
    );
    for (path, meta) in [
        ("agent-parent-1", Some("agent_depth1")),
        ("agent-a2", Some("agent_depth2")),
        ("agent-a3", Some("agent_forked_skill")),
        ("agent-a4", Some("agent_old")),
        ("agent-a5", None),
        ("workflows/run-1/agent-w1", Some("workflow_subagent")),
    ] {
        home.copy_fixture(
            "claude_code/subagent.jsonl",
            &format!("{slug}/main/subagents/{path}.jsonl"),
        );
        if let Some(meta) = meta {
            home.copy_fixture(
                &format!("claude_code/{meta}.meta.json"),
                &format!("{slug}/main/subagents/{path}.meta.json"),
            );
        }
    }
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    let answer = api::call_tree(&ctx, &Filters::default(), "claude-code", "main").unwrap();
    insta::with_settings!({
        description => "A new analysis (compatible). A change here changes the CLI JSON and the MCP tool: see the top of tests/it/output_contract.rs.",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("call_tree", text(&home, &answer));
    });

    // The nodes add up to the session, and nothing private is in the answer.
    let root = &answer.data.root;
    fn sum(n: &agentlens_core::analyzers::calls::CallNode) -> (u64, u64) {
        n.children
            .iter()
            .map(sum)
            .fold((n.requests, n.input), |a, b| (a.0 + b.0, a.1 + b.1))
    }
    let (requests, input) = sum(root);
    let timeline = api::timeline(&ctx, &Filters::default(), "claude-code", "main").unwrap();
    assert!(requests >= timeline.data.points.len() as u64);
    assert!(input > 0);
    let json = serde_json::to_string(&answer.data).unwrap();
    for secret in ["toolu_0", "find things", "forked skill", "/secret/path"] {
        assert!(!json.contains(secret), "{secret} leaked");
    }
    assert!(
        root.children
            .iter()
            .any(|c| c.agent_id.as_deref() == Some("a5") && !c.linked)
    );
    let parent = root
        .children
        .iter()
        .find(|c| c.agent_id.as_deref() == Some("parent-1"))
        .unwrap();
    assert_eq!(parent.children[0].agent_id.as_deref(), Some("a2"));
    assert!(parent.children[0].linked);
}

/// The compactions of a session are `compaction` nodes under the root, in order (compatible: a node
/// kind was added).
#[test]
fn the_call_tree_has_a_node_per_compaction() {
    let home = TempHome::new();
    home.copy_fixture(
        "claude_code/two_compactions.jsonl",
        ".claude/projects/-work-demo/compact-2.jsonl",
    );
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    let answer = api::call_tree(&ctx, &Filters::default(), "claude-code", "compact-2").unwrap();
    let kinds: Vec<_> = answer.data.root.children.iter().map(|c| c.kind).collect();
    let compactions = kinds
        .iter()
        .filter(|k| **k == agentlens_core::analyzers::calls::NodeKind::Compaction)
        .count();
    assert_eq!(compactions, 2, "{kinds:?}");
    assert_eq!(answer.data.thinned_from, None);
}

/// The timeline of a session that delegated to a subagent has an `agent-call` marker. This is a
/// compatible change (a marker kind was added): the `timeline` snapshot has no agent runs.
#[test]
fn the_timeline_of_a_session_with_a_subagent_has_an_agent_call_marker() {
    let home = TempHome::new();
    let slug = ".claude/projects/-work-demo";
    home.copy_fixture(
        "claude_code/main_with_subagent.jsonl",
        &format!("{slug}/main.jsonl"),
    );
    home.copy_fixture(
        "claude_code/subagent.jsonl",
        &format!("{slug}/main/subagents/agent-a1.jsonl"),
    );
    home.copy_fixture(
        "claude_code/agent_depth1.meta.json",
        &format!("{slug}/main/subagents/agent-a1.meta.json"),
    );
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    let body = text(
        &home,
        &api::timeline(&ctx, &claude(), "claude-code", "main").unwrap(),
    );
    insta::with_settings!({
        description => "The agent-call marker (compatible: a marker kind was added).",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("timeline_agent_call", body);
    });
}

/// The resources analysis is a new analysis: a compatible change (an analysis was added). The
/// samples name three sessions of the home; one session of each client stays without data.
#[test]
fn the_resources_analysis_keeps_its_shape() {
    let (home, ctx) = setup();
    let line = |second: u64, session: &str, kind: &str, bytes: u64| {
        format!(
            "{{\"v\":1,\"at_ms\":{},\"terminal_id\":\"t-{session}\",\"session_id\":\"{session}\",\
             \"memory_bytes\":{bytes},\"memory_kind\":\"{kind}\",\"cpu_percent\":50,\"processes\":[\
             {{\"command\":\"demo-build --flag\",\"memory_bytes\":{bytes},\"memory_kind\":\"{kind}\",\
             \"cpu_percent\":40}}]}}\n",
            1_790_000_000_000 + second * 1000,
        )
    };
    home.write(
        "state/resources.jsonl",
        [
            line(10, "typed_skill", "pss", 4000),
            line(20, "typed_skill", "rss", 3000),
            line(30, "cp-1", "rss", 2000),
        ]
        .concat(),
    );
    let ctx = Context {
        env: ctx.env.with_var(
            "POIMEN_STATE_DIR",
            home.path().join("state").to_string_lossy(),
        ),
        ..ctx
    };
    let answer = api::resources(&ctx, &all(), "session", 10).unwrap();
    insta::with_settings!({
        description => "A new analysis (compatible). A change here changes every client of it: see the top of tests/it/output_contract.rs.",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("resources", text(&home, &answer));
    });

    // The filters select the sessions; the samples of the others are left out without a warning.
    let claude_only = api::resources(&ctx, &claude(), "project", 10).unwrap();
    assert_eq!(claude_only.data.sessions_with_data, 1);
    // The sample of the Copilot CLI session is not reported as fitting none.
    assert_eq!(claude_only.warnings, 0);
    let one = Filters {
        session: vec!["typed_skill".into()],
        ..all()
    };
    let one = api::resources(&ctx, &one, "session", 10).unwrap().data;
    assert_eq!((one.sessions, one.sessions_with_data), (1, 1));
    for none in [
        Filters {
            since: Some("2027-01-01".into()),
            tz: Some("UTC".into()),
            ..Filters::default()
        },
        Filters {
            roles: vec!["no-such-role".into()],
            ..all()
        },
    ] {
        let data = api::resources(&ctx, &none, "project", 10).unwrap().data;
        assert_eq!(
            (data.sessions, data.rows.len(), data.commands.len()),
            (0, 0, 0)
        );
    }
    assert!(api::resources(&ctx, &all(), "model", 10).is_err());
}

#[test]
fn the_json_of_the_budgets_keeps_its_shape() {
    let (home, ctx) = setup();
    // On 2026-10-04 one session used the priced model; the model of the others has no price, nor has
    // the one of the Copilot CLI session, moved into the month here.
    let copilot = ".copilot/session-state/cp-1/events.jsonl";
    let events = std::fs::read_to_string(home.path().join(copilot)).unwrap();
    home.write(copilot, events.replace("2026-07-15", "2026-10-01"));
    home.write(
        ".config/agentlens/prices.json",
        r#"{"claude-opus-4-8": {"input": 10, "output": 10, "cache_write": 10, "cache_read": 10}}"#,
    );
    home.write(
        ".config/agentlens/budgets.json",
        r#"{"budgets": [
            {"amount_usd": 200, "per": "month"},
            {"name": "demo", "amount_usd": 0.8, "per": "day", "source": "claude-code", "project": "/work/demo", "warn_at_percent": 70},
            {"amount_usd": 0.5, "per": "week"},
            {"amount_usd": 10, "per": "month", "source": "copilot-cli"}
        ]}"#,
    );
    let now = "2026-10-04T12:00:00Z".parse().unwrap();
    let answer = api::budget_at(&ctx, Some("UTC"), now).unwrap();
    let states: Vec<&str> = answer.data.budgets.iter().map(|b| b.state.id()).collect();
    assert_eq!(states, ["ok", "warning", "exceeded", "unknown"]);
    insta::with_settings!({
        description => "A new analysis (compatible). A change here changes every client of it: see the top of tests/it/output_contract.rs.",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("budget", text(&home, &answer));
    });
}

#[test]
fn the_json_of_the_live_sessions_keeps_its_shape() {
    let (home, ctx) = setup();
    // Moved to the day of the sessions with context sizes: a Claude Code session with a subagent that
    // is still active, on a priced model, and a Copilot CLI session with an open run and no request.
    let move_to = |rel: &str, from: &str, to: &str| {
        let path = home.path().join(rel);
        let text = std::fs::read_to_string(&path).unwrap();
        home.write(rel, text.replace(from, to));
    };
    let slug = ".claude/projects/-work-demo";
    let (main, sub) = (
        format!("{slug}/main.jsonl"),
        format!("{slug}/main/subagents/agent-a1.jsonl"),
    );
    home.copy_fixture("claude_code/main_with_subagent.jsonl", &main);
    home.copy_fixture("claude_code/subagent.jsonl", &sub);
    home.copy_fixture(
        "claude_code/agent_depth1.meta.json",
        &format!("{slug}/main/subagents/agent-a1.meta.json"),
    );
    for rel in [&main, &sub] {
        move_to(rel, "2026-10-01T", "2026-10-03T");
        move_to(rel, "claude-test-1", "claude-opus-4-8");
    }
    let copilot = ".copilot/session-state/cp-1/events.jsonl";
    let events = std::fs::read_to_string(home.path().join(copilot)).unwrap();
    let running: Vec<String> = events
        .lines()
        .filter(|l| !l.contains("session.shutdown"))
        .map(|l| l.replace("2026-07-15T04", "2026-10-03T11") + "\n")
        .collect();
    home.write(copilot, running.concat());
    home.write(
        ".config/agentlens/prices.json",
        r#"{"claude-test": {"context_window": 200000},
            "claude-opus-4-8": {"input": 10, "output": 10, "cache_write": 10, "cache_read": 10, "context_window": 200000}}"#,
    );
    let now = "2026-10-03T12:01:00Z".parse().unwrap();
    // The home also has a session after this instant, so the sessions are named.
    let expected = ["main", "near_limit", "two_compactions", "cp-1"];
    let filters = Filters {
        session: expected.map(str::to_owned).to_vec(),
        ..Filters::default()
    };
    let answer = api::live_at(&ctx, &filters, 90, now).unwrap();
    let ids: Vec<&str> = answer.data.sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, expected);
    insta::with_settings!({
        description => "A new analysis (compatible). A change here changes every client of it: see the top of tests/it/output_contract.rs.",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("live", text(&home, &answer));
    });
}
