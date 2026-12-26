use crate::support::TempHome;
use agentlens_core::adapter::{Adapter, SessionFilter};
use agentlens_core::adapters::otel::OtelAdapter;
use agentlens_core::adapters::registry_with_otel;
use agentlens_core::model::{EventKind, SessionEvents, SkillTrigger, Source, ToolStatus, Usage};

fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/otel/claude.jsonl")
}

fn read() -> Vec<SessionEvents> {
    let home = TempHome::new();
    let adapter = OtelAdapter::new(vec![fixture_path()]);
    adapter
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .collect()
}

fn session(id: &str) -> SessionEvents {
    read().into_iter().find(|s| s.session.id == id).unwrap()
}

fn usages(se: &SessionEvents) -> Vec<&Usage> {
    se.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Usage(u) => Some(u),
            _ => None,
        })
        .collect()
}

#[test]
fn detects_only_existing_files() {
    let home = TempHome::new();
    assert!(!OtelAdapter::new(vec![]).detect(&home.env()).found);
    assert!(
        !OtelAdapter::new(vec!["/no/such/file".into()])
            .detect(&home.env())
            .found
    );
    assert!(
        OtelAdapter::new(vec![fixture_path()])
            .detect(&home.env())
            .found
    );
}

#[test]
fn api_requests_become_measured_usage_with_cost_and_skill_attribution() {
    let se = session("otel-session-1");
    assert_eq!(se.session.source, Source::ClaudeCode);
    assert_eq!(se.session.model.as_deref(), Some("claude-test-1"));
    let u = usages(&se);
    assert_eq!(u.len(), 2);
    assert!(u.iter().all(|u| u.measured));
    assert_eq!(
        (u[0].input, u[0].output, u[0].cache_read, u[0].cache_write),
        (100, 20, 1000, 300)
    );
    assert_eq!(u[0].cost_usd, Some(0.25));
    assert_eq!(u[0].skill.as_deref(), Some("demo"));
    assert!(!u[0].subagent);
    assert!(u[1].subagent, "query_source Explore is a subagent");
    assert_eq!(u[1].skill, None);
}

#[test]
fn skills_prompts_and_tools_are_mapped_without_their_content() {
    let se = session("otel-session-1");
    let skills: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::SkillInvoked(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(skills.len(), 1);
    assert_eq!(
        (skills[0].name.as_str(), skills[0].trigger),
        ("demo", SkillTrigger::User)
    );
    assert_eq!(
        se.events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::UserTurn))
            .count(),
        1
    );
    let calls: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (
            calls[0].name.as_str(),
            calls[0].status,
            calls[0].duration_ms
        ),
        ("Bash", ToolStatus::Ok, Some(120))
    );
    assert_eq!(calls[1].status, ToolStatus::Error);
    let json = serde_json::to_string(&se).unwrap();
    assert!(!json.contains("SECRET-COMMAND") && !json.contains("REDACTED"));
}

#[test]
fn events_are_ordered_by_time_and_the_nano_timestamp_is_understood() {
    let se = session("otel-session-1");
    let times: Vec<_> = se.events.iter().map(|e| e.at).collect();
    let mut sorted = times.clone();
    sorted.sort();
    assert_eq!(times, sorted);
    assert_eq!(
        se.session.started_at.unwrap().to_string(),
        "2026-10-05T10:00:00Z"
    );
    let two = session("otel-session-2");
    assert_eq!(
        two.events.len(),
        1,
        "eventName and timeUnixNano are accepted"
    );
    assert_eq!(two.events[0].at.unwrap().as_second(), 1_790_000_000);
}

#[test]
fn other_signals_and_unknown_records_are_counted_in_one_warning() {
    let all = read();
    let warnings: Vec<_> = all.iter().flat_map(|s| &s.warnings).collect();
    assert_eq!(warnings.len(), 1);
    let m = &warnings[0].message;
    for needle in [
        "resourceMetrics (1)",
        "resourceSpans (1)",
        "invalid JSON (1)",
        "records without session.id (1)",
        "other log records (1)",
        "event claude_code.tool_decision (1)",
    ] {
        assert!(m.contains(needle), "{needle} missing in {m}");
    }
}

fn export_line(session: &str, requests: &[(&str, u64, &str)]) -> String {
    let records: Vec<String> = requests
        .iter()
        .map(|(at, input, skill)| {
            format!(
                r#"{{"eventName":"claude_code.api_request","attributes":[{{"key":"event.timestamp","value":{{"stringValue":"{at}"}}}},{{"key":"input_tokens","value":{{"intValue":"{input}"}}}},{{"key":"cost_usd","value":{{"doubleValue":0.5}}}},{{"key":"skill.name","value":{{"stringValue":"{skill}"}}}}]}}"#
            )
        })
        .collect();
    format!(
        r#"{{"resourceLogs":[{{"resource":{{"attributes":[{{"key":"session.id","value":{{"stringValue":"{session}"}}}}]}},"scopeLogs":[{{"logRecords":[{}]}}]}}]}}"#,
        records.join(",")
    ) + "\n"
}

fn merged_inputs(home: &TempHome, only: &[Source]) -> Vec<SessionEvents> {
    let registry = registry_with_otel(vec![home.path().join("export.jsonl")]);
    registry
        .sessions(&home.env(), &SessionFilter::default(), only)
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn an_export_enriches_the_local_copy_of_the_session() {
    let home = TempHome::new();
    home.copy_fixture(
        "claude_code/context.jsonl",
        ".claude/projects/-work-demo/context.jsonl",
    );
    // The local session has requests at 09:00:05, 09:00:10 and 09:00:30.
    home.write(
        "export.jsonl",
        export_line(
            "context",
            &[
                ("2026-10-02T09:00:05Z", 11, "demo"),
                ("2026-10-02T09:00:10Z", 22, "demo"),
            ],
        ),
    );
    let all = merged_inputs(&home, &[Source::ClaudeCode]);
    assert_eq!(all.len(), 1, "counted once");
    let se = &all[0];
    let u = usages(se);
    assert_eq!(u.len(), 3);
    // The first two come from the export (measured cost, skill attribution) ...
    assert_eq!(
        (u[0].input, u[0].cost_usd, u[0].skill.as_deref()),
        (11, Some(0.5), Some("demo"))
    );
    assert_eq!(u[1].input, 22);
    // ... the last one is outside its range and stays local.
    assert_eq!(
        (u[2].input, u[2].cost_usd, u[2].skill.clone()),
        (20, None, None)
    );
    // Project, compaction and context items are local.
    assert_eq!(
        se.session.project_dir.as_deref(),
        Some(std::path::Path::new("/work/demo"))
    );
    assert_eq!(
        se.events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Compaction))
            .count(),
        1
    );
    assert!(
        se.events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ContextItem(_)))
    );
}

#[test]
fn exported_sessions_without_a_local_copy_stay_and_source_otel_selects_the_import() {
    let home = TempHome::new();
    home.copy_fixture(
        "claude_code/context.jsonl",
        ".claude/projects/-work-demo/context.jsonl",
    );
    home.write(
        "export.jsonl",
        export_line("only-in-export", &[("2026-10-03T09:00:05Z", 5, "demo")]),
    );
    let all = merged_inputs(&home, &[]);
    let ids: Vec<_> = all.iter().map(|s| s.session.id.as_str()).collect();
    assert!(
        ids.contains(&"context") && ids.contains(&"only-in-export"),
        "{ids:?}"
    );
    let only_otel = merged_inputs(&home, &[Source::Otel]);
    assert_eq!(only_otel.len(), 1);
    assert_eq!(only_otel[0].session.id, "only-in-export");
}

// ---- Copilot CLI file exporter (spans) ----

fn copilot_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/otel/copilot_cli.jsonl")
}

fn copilot_sessions() -> Vec<SessionEvents> {
    let home = TempHome::new();
    OtelAdapter::new(vec![copilot_path()])
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .collect()
}

fn copilot() -> SessionEvents {
    let mut all = copilot_sessions();
    let i = all
        .iter()
        .position(|s| s.session.id == "conv-synthetic-1")
        .expect("the conversation");
    all.swap_remove(i)
}

#[test]
fn copilot_spans_become_a_copilot_cli_session() {
    let all = copilot_sessions();
    let se = all
        .iter()
        .find(|s| s.session.id == "conv-synthetic-1")
        .unwrap();
    assert_eq!(se.session.source, Source::CopilotCli);
    assert_eq!(se.session.model.as_deref(), Some("model-x-2026"));
    assert_eq!(
        all.iter()
            .filter(|s| s.session.source == Source::CopilotCli)
            .count(),
        1,
        "notifications and metrics do not create sessions"
    );
}

#[test]
fn chat_spans_are_measured_usage_without_double_counting_the_cache() {
    let se = copilot();
    let u = usages(&se);
    assert_eq!(u.len(), 3);
    assert!(u.iter().all(|u| u.measured && u.cost_usd.is_none()));
    // input_tokens (1000) includes cache read (600) and write (300).
    let first = u[0];
    assert_eq!(
        (
            first.input,
            first.output,
            first.cache_read,
            first.cache_write,
            first.reasoning
        ),
        (100, 100, 600, 300, 40)
    );
    assert_eq!(first.total_input(), 1000);
    assert_eq!(first.premium_requests, Some(1.0));
    // Ended at T+6.5 s: the time the local session store stamps the request with.
    let at = se
        .events
        .iter()
        .find(|e| matches!(e.kind, EventKind::Usage(_)))
        .and_then(|e| e.at)
        .unwrap();
    assert_eq!(at.as_millisecond(), 1780000006500);
}

#[test]
fn an_agent_nested_in_the_main_agent_is_a_subagent() {
    let se = copilot();
    let u = usages(&se);
    assert_eq!(u.iter().filter(|u| u.subagent).count(), 1);
    assert_eq!(u.iter().find(|u| u.subagent).unwrap().input, 100);
}

#[test]
fn tool_spans_do_not_claim_success_when_the_span_is_silent() {
    let se = copilot();
    let tools: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tools.len(), 2);
    let glob = tools.iter().find(|t| t.name == "glob").unwrap();
    assert_eq!(glob.status, ToolStatus::Unknown);
    assert_eq!(glob.duration_ms, Some(10));
    assert_eq!(
        tools.iter().find(|t| t.name == "view").unwrap().status,
        ToolStatus::Error
    );
    assert!(tools.iter().all(|t| t.input_summary.is_none()));
}

#[test]
fn the_user_message_event_is_a_user_turn() {
    let se = copilot();
    assert_eq!(
        se.events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::UserTurn))
            .count(),
        1
    );
}

#[test]
fn metrics_are_counted_as_skipped() {
    let se = copilot();
    assert!(
        se.warnings
            .iter()
            .any(|w| w.message.contains("metrics (1)")),
        "{:?}",
        se.warnings
    );
}

#[test]
fn a_copilot_export_replaces_the_usage_of_the_local_session_it_covers() {
    use agentlens_core::adapter::merge_export;
    use agentlens_core::model::Session;

    let export = copilot();
    let mut local = SessionEvents::new(Session::new("conv-synthetic-1", Source::CopilotCli));
    // A local request inside the exported range and one long before it.
    // The first one is stamped 3 ms before the span ended, like the real session store does.
    for ms in [1780000006497_i64, 1700000000000] {
        local.push(
            jiff::Timestamp::from_millisecond(ms).ok(),
            EventKind::Usage(Usage {
                input: 7,
                measured: true,
                ..Usage::default()
            }),
        );
    }
    let merged = merge_export(local, export);
    let inputs: Vec<u64> = usages(&merged).iter().map(|u| u.input).collect();
    assert_eq!(inputs.len(), 4, "3 exported + 1 local outside the range");
    assert_eq!(inputs.iter().filter(|i| **i == 7).count(), 1);
}

// ---- VS Code Copilot (same agent host and schema as Copilot CLI) ----

#[test]
fn a_vscode_copilot_export_reads_like_the_cli_and_skips_host_spans() {
    let home = TempHome::new();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/otel/vscode_copilot.jsonl");
    let adapter = OtelAdapter::new(vec![path]);
    let all: Vec<SessionEvents> = adapter
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(all.len(), 1);
    let se = &all[0];
    assert_eq!(se.session.id, "conv-synthetic-vscode");
    assert_eq!(se.session.source, Source::CopilotCli);
    let u = usages(se);
    assert_eq!(u.len(), 2);
    assert!(u.iter().all(|u| u.measured));
    assert_eq!(u[0].input, 100, "2000 minus 1900 cache write");
    assert_eq!(u[1].cache_read, 1900);
    assert_eq!(u[1].input, 100, "2200 minus 1900 read minus 200 write");
    assert_eq!(
        se.events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::ToolCall(_)))
            .count(),
        1
    );
    assert_eq!(
        se.events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::UserTurn))
            .count(),
        1
    );
}

fn runs(se: &SessionEvents) -> Vec<&EventKind> {
    se.events
        .iter()
        .map(|e| &e.kind)
        .filter(|k| matches!(k, EventKind::AgentRun { .. }))
        .collect()
}

#[test]
fn a_nested_agent_span_is_a_run_called_through_its_tool_span() {
    let se = copilot();
    let r = runs(&se);
    assert_eq!(r.len(), 1, "the outermost agent is the main session");
    let EventKind::AgentRun {
        agent_id,
        parent_agent_id,
        tool_use_id,
        depth,
        started_at,
        ended_at,
        ..
    } = r[0]
    else {
        unreachable!()
    };
    assert_eq!(agent_id, "agent2");
    assert_eq!(*parent_agent_id, None, "its caller is the main agent");
    assert_eq!(tool_use_id.as_deref(), Some("call_1"));
    assert_eq!(*depth, Some(1));
    assert_eq!(started_at.as_second(), 1780000040);
    assert_eq!(ended_at.unwrap().as_second(), 1780000050);
}

#[test]
fn requests_inside_a_subagent_carry_the_run_id() {
    let se = copilot();
    let u = usages(&se);
    let sub = u.iter().find(|u| u.subagent).unwrap();
    assert_eq!(
        sub.agent.as_ref().and_then(|a| a.agent_id.as_deref()),
        Some("agent2")
    );
    assert!(u.iter().filter(|u| !u.subagent).all(|u| u.agent.is_none()));
}

fn span(id: &str, parent: Option<&str>, op: &str, extra: &str) -> String {
    let parent = parent.map_or(String::new(), |p| format!(r#""parentSpanId":"{p}","#));
    format!(
        r#"{{"type":"span","spanId":"{id}",{parent}"name":"{op}","startTime":[1780000100,0],"endTime":[1780000110,0],"attributes":{{"gen_ai.operation.name":"{op}","gen_ai.conversation.id":"conv-nest"{extra}}},"status":{{"code":0}},"events":[]}}"#
    )
}

#[test]
fn deeper_agents_name_their_calling_run_and_tool_call() {
    let home = TempHome::new();
    let lines = [
        span("m", None, "invoke_agent", ""),
        span(
            "t1",
            Some("m"),
            "execute_tool",
            r#","gen_ai.tool.name":"task","gen_ai.tool.call.id":"call_a""#,
        ),
        span(
            "s1",
            Some("t1"),
            "invoke_agent",
            r#","gen_ai.agent.name":"general""#,
        ),
        span(
            "t2",
            Some("s1"),
            "execute_tool",
            r#","gen_ai.tool.name":"task","gen_ai.tool.call.id":"call_b""#,
        ),
        span("s2", Some("t2"), "invoke_agent", ""),
        span(
            "c2",
            Some("s2"),
            "chat",
            r#","gen_ai.usage.input_tokens":10"#,
        ),
    ];
    let path = home.write("nest.jsonl", lines.join("\n") + "\n");
    let se = OtelAdapter::new(vec![path])
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .find(|s| s.session.id == "conv-nest")
        .unwrap();
    let mut got: Vec<_> = runs(&se)
        .into_iter()
        .map(|k| match k {
            EventKind::AgentRun {
                agent_id,
                parent_agent_id,
                tool_use_id,
                agent_type,
                depth,
                ..
            } => (
                agent_id.clone(),
                parent_agent_id.clone(),
                tool_use_id.clone(),
                agent_type.clone(),
                *depth,
            ),
            _ => unreachable!(),
        })
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            (
                "s1".to_owned(),
                None,
                Some("call_a".to_owned()),
                Some("general".to_owned()),
                Some(1)
            ),
            (
                "s2".to_owned(),
                Some("s1".to_owned()),
                Some("call_b".to_owned()),
                None,
                Some(2)
            ),
        ]
    );
    let chat = usages(&se).remove(0);
    assert_eq!(
        chat.agent.as_ref().and_then(|a| a.agent_id.as_deref()),
        Some("s2")
    );
}

#[test]
fn tool_calls_and_requests_inside_a_subagent_name_its_run() {
    let home = TempHome::new();
    let lines = [
        span("m", None, "invoke_agent", ""),
        span(
            "t1",
            Some("m"),
            "execute_tool",
            r#","gen_ai.tool.name":"task","gen_ai.tool.call.id":"call_a""#,
        ),
        span("s1", Some("t1"), "invoke_agent", ""),
        span(
            "t2",
            Some("s1"),
            "execute_tool",
            r#","gen_ai.tool.name":"grep""#,
        ),
        span(
            "c1",
            Some("s1"),
            "chat",
            r#","gen_ai.usage.input_tokens":10"#,
        ),
        span(
            "c0",
            Some("m"),
            "chat",
            r#","gen_ai.usage.input_tokens":20"#,
        ),
    ];
    let path = home.write("nest.jsonl", lines.join("\n") + "\n");
    let se = OtelAdapter::new(vec![path])
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .find(|s| s.session.id == "conv-nest")
        .unwrap();
    let mut got: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some((c.name.clone(), e.agent_id.as_deref())),
            EventKind::Usage(u) => Some((format!("chat:{}", u.input), e.agent_id.as_deref())),
            EventKind::AgentRun { .. } => {
                assert_eq!(e.agent_id, None);
                None
            }
            _ => None,
        })
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("chat:10".to_owned(), Some("s1")),
            ("chat:20".to_owned(), None),
            ("grep".to_owned(), Some("s1")),
            // The call that started the run belongs to its caller, the main agent.
            ("task".to_owned(), None),
        ]
    );
}

#[test]
fn the_copilot_fixture_ties_only_the_request_of_its_subagent() {
    // The tool spans of `copilot_cli.jsonl` hang under the main agent, so they name no run.
    let se = copilot();
    let tied: Vec<_> = se
        .events
        .iter()
        .filter_map(|e| Some((&e.kind, e.agent_id.as_deref()?)))
        .map(|(k, id)| (matches!(k, EventKind::Usage(_)), id))
        .collect();
    assert_eq!(tied, [(true, "agent2")]);
}

#[test]
fn claude_code_signals_name_no_run() {
    // The Claude Code export has no agent spans: a request flagged as a subagent's stays unnamed.
    assert!(
        read()
            .iter()
            .flat_map(|se| &se.events)
            .all(|e| e.agent_id.is_none())
    );
}

const PROMPT: &str = r#"{"resourceLogs":[{"scopeLogs":[{"logRecords":[{"timeUnixNano":"1760000000000000000","body":{"stringValue":"claude_code.user_prompt"},"attributes":[{"key":"session.id","value":{"stringValue":"s"}}]}]}]}]}"#;

fn read_export(home: &TempHome, contents: &[u8]) -> (std::path::PathBuf, Vec<SessionEvents>) {
    let path = home.write("export.jsonl", contents);
    let sessions = OtelAdapter::new(vec![path.clone()])
        .sessions(&home.env(), &SessionFilter::default())
        .map(|r| r.unwrap())
        .collect();
    (path, sessions)
}

#[test]
fn a_half_written_last_line_is_left_out_without_a_warning() {
    let home = TempHome::new();
    let contents = format!("{PROMPT}\n{PROMPT}\n{}", &PROMPT[..50]);
    let (_, all) = read_export(&home, contents.as_bytes());
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].warnings, []);
    assert_eq!(all[0].events.len(), 2);
}

#[test]
fn a_line_with_invalid_utf8_or_json_is_skipped_and_the_rest_is_read() {
    let home = TempHome::new();
    let mut bytes = format!("{PROMPT}\n").into_bytes();
    bytes.extend_from_slice(b"{\"x\":\"\xff\"}\n{broken\n");
    bytes.extend_from_slice(format!("{PROMPT}\n").as_bytes());
    let (path, all) = read_export(&home, &bytes);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].events.len(), 2);
    let w = &all[0].warnings;
    assert_eq!(w.len(), 2, "{w:?}");
    assert_eq!(w[0].location, Some(format!("{}:2", path.display())));
    assert!(w[0].message.contains("UTF-8"));
    assert!(w[1].message.contains("invalid JSON (1)"));
}
