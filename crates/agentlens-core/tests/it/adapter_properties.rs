//! Property tests of the Claude Code and Copilot CLI line parsers: whatever a line holds, the
//! adapter returns the session, keeps the good records and neither panics nor fails.

use crate::support::TempHome;
use agentlens_core::adapter::{Adapter, SessionFilter};
use agentlens_core::adapters::claude_code::ClaudeCodeAdapter;
use agentlens_core::adapters::copilot_cli::CopilotCliAdapter;
use agentlens_core::model::{EventKind, SessionEvents};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{Map, Value, json};

/// Each case writes files; the number is bounded so that the tests stay quick in CI.
const CASES: u32 = 64;

#[derive(Debug, Clone, Copy)]
enum Client {
    ClaudeCode,
    CopilotCli,
}

/// Keys the parsers read, so that arbitrary values reach beyond the first lookup.
const KEYS: &[&str] = &[
    "type",
    "subtype",
    "timestamp",
    "message",
    "content",
    "usage",
    "id",
    "requestId",
    "model",
    "name",
    "input",
    "command",
    "file_path",
    "path",
    "skill",
    "tool_use_id",
    "is_error",
    "isMeta",
    "isSidechain",
    "attachment",
    "addedNames",
    "addedLines",
    "files",
    "data",
    "toolCallId",
    "parentToolCallId",
    "toolName",
    "arguments",
    "success",
    "modelMetrics",
    "requests",
    "cost",
    "inputTokens",
    "outputTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "input_tokens",
    "output_tokens",
    "cache_creation",
];

/// Values the parsers compare with.
const WORDS: &[&str] = &[
    "assistant",
    "user",
    "attachment",
    "system",
    "compact_boundary",
    "local_command",
    "text",
    "tool_use",
    "tool_result",
    "Bash",
    "Skill",
    "Read",
    "bash",
    "task",
    "session.start",
    "tool.execution_start",
    "tool.execution_complete",
    "subagent.started",
    "session.usage_record",
    "session.shutdown",
    "hook.start",
    "skill_listing",
    "deferred_tools_delta",
    "2026-10-01T10:00:00Z",
    "-9999-01-01T00:00:00Z",
    "9999-12-30T22:00:00Z",
    "git commit -m 'fix: x (#1)'",
    "cat skills/a/SKILL.md",
    "<command-name>/x</command-name>",
];

fn leaf() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        Just(Value::from(u64::MAX)),
        Just(Value::from(1e308)),
        proptest::sample::select(WORDS).prop_map(Value::from),
        any::<String>().prop_map(Value::from),
    ]
}

fn arbitrary_json() -> impl Strategy<Value = Value> {
    leaf().prop_recursive(4, 32, 6, |inner| {
        let key = prop_oneof![
            4 => proptest::sample::select(KEYS).prop_map(str::to_owned),
            1 => any::<String>(),
        ];
        prop_oneof![
            vec(inner.clone(), 0..4).prop_map(Value::from),
            vec((key, inner), 0..6)
                .prop_map(|e| Value::Object(e.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

/// One valid line of every kind the parser reads.
fn templates(client: Client) -> Vec<Value> {
    let at = "2026-10-01T10:00:01Z";
    match client {
        Client::ClaudeCode => {
            let line = |kind: &str, extra: Value| {
                let mut v = json!({"type": kind, "timestamp": at, "cwd": "/work/demo",
                    "gitBranch": "main", "requestId": "r1"});
                if let (Some(v), Some(extra)) = (v.as_object_mut(), extra.as_object()) {
                    v.extend(extra.clone());
                }
                v
            };
            let tool = |id: &str, name: &str, input: Value| json!({"type": "tool_use", "id": id, "name": name, "input": input});
            vec![
                line(
                    "assistant",
                    json!({"message": {"id": "m1", "model": "claude-test-1",
                    "usage": {"input_tokens": 10, "output_tokens": 5,
                        "cache_read_input_tokens": 3, "cache_creation_input_tokens": 2,
                        "cache_creation": {"ephemeral_1h_input_tokens": 1},
                        "output_tokens_details": {"thinking_tokens": 1}},
                    "content": [
                        tool("t1", "Bash", json!({"command": "git commit -m 'é€😀 (#1)'"})),
                        tool("t2", "Skill", json!({"skill": "demo"})),
                        tool("t3", "Edit", json!({"file_path": "/work/skills/demo/é.md"}))]}}),
                ),
                line(
                    "user",
                    json!({"message": {"content": [
                    {"type": "tool_result", "tool_use_id": "t1", "is_error": false}]}}),
                ),
                line(
                    "user",
                    json!({"message": {"content": "<command-name>/demo</command-name>"}}),
                ),
                line(
                    "user",
                    json!({"isMeta": true, "sourceToolUseID": "t2", "message":
                    {"content": "Base directory for this skill: /work/skills/demo"}}),
                ),
                line(
                    "attachment",
                    json!({"attachment": {"type": "deferred_tools_delta",
                    "addedNames": ["a"], "addedLines": ["é"],
                    "surfacedDefinitions": [{"name": "a", "definition": {}}]}}),
                ),
                line(
                    "attachment",
                    json!({"attachment": {"type": "instructions",
                    "files": [{"path": "/work/demo/AGENTS.md", "content": "ü"}]}}),
                ),
                line("system", json!({"subtype": "compact_boundary"})),
            ]
        }
        Client::CopilotCli => {
            let line =
                |kind: &str, data: Value| json!({"type": kind, "timestamp": at, "data": data});
            let tokens = json!({"inputTokens": 100, "outputTokens": 5, "cacheReadTokens": 3,
                "cacheWriteTokens": 2, "reasoningTokens": 1, "model": "model-a", "cost": 1.0,
                "initiator": "user", "copilotUsage": {"totalNanoAiu": 5}});
            vec![
                line(
                    "session.start",
                    json!({"context": {"cwd": "/work/demo", "branch": "main"}}),
                ),
                line("user.message", json!({"content": "é€😀"})),
                line(
                    "skill.invoked",
                    json!({"name": "demo", "path": "/work/skills/demo", "content": "ü"}),
                ),
                line(
                    "tool.execution_start",
                    json!({"toolCallId": "c1", "toolName": "bash",
                        "arguments": {"command": "git commit -m 'é (#1)'"}}),
                ),
                line(
                    "tool.execution_complete",
                    json!({"toolCallId": "c1", "success": true}),
                ),
                line(
                    "hook.start",
                    json!({"hookInvocationId": "h1", "hookType": "preToolUse"}),
                ),
                line(
                    "hook.end",
                    json!({"hookInvocationId": "h1", "success": true}),
                ),
                line("permission.requested", json!({"requestId": "p1"})),
                line("permission.completed", json!({"requestId": "p1"})),
                line(
                    "subagent.started",
                    json!({"toolCallId": "s1", "agentName": "explore"}),
                ),
                line(
                    "subagent.completed",
                    json!({"toolCallId": "s1", "parentToolCallId": "s1"}),
                ),
                line("session.usage_record", json!({"usage": tokens})),
                line(
                    "session.shutdown",
                    json!({"currentModel": "model-a", "modelMetrics": {"model-a":
                        {"usage": tokens, "requests": {"cost": 1}, "totalNanoAiu": 5}}}),
                ),
            ]
        }
    }
}

/// A request that must survive whatever else the file holds.
fn anchor(client: Client) -> String {
    let v = match client {
        Client::ClaudeCode => json!({"type": "assistant", "timestamp": "2026-10-01T10:00:00Z",
            "requestId": "anchor", "message": {"id": "anchor", "model": "claude-test-1",
                "usage": {"input_tokens": 7, "output_tokens": 3}}}),
        Client::CopilotCli => json!({"type": "session.usage_record",
            "timestamp": "2026-10-01T10:00:00Z",
            "data": {"usage": {"inputTokens": 7, "outputTokens": 3}}}),
    };
    v.to_string()
}

/// Reads one session holding `content`; for Claude Code also as its subagent transcript.
fn read(client: Client, content: &[u8]) -> SessionEvents {
    let home = TempHome::new();
    let env = home.env();
    let filter = SessionFilter::default();
    let results: Vec<_> = match client {
        Client::ClaudeCode => {
            home.write(".claude/projects/-work-demo/p.jsonl", content);
            home.write(
                ".claude/projects/-work-demo/p/subagents/agent-a.jsonl",
                content,
            );
            home.write(
                ".claude/projects/-work-demo/p/subagents/agent-a.meta.json",
                r#"{"agentType": "explore"}"#,
            );
            ClaudeCodeAdapter.sessions(&env, &filter).collect()
        }
        Client::CopilotCli => {
            home.write(".copilot/session-state/p/events.jsonl", content);
            CopilotCliAdapter.sessions(&env, &filter).collect()
        }
    };
    assert_eq!(results.len(), 1);
    results
        .into_iter()
        .next()
        .unwrap()
        .expect("one bad record must not fail the session")
}

fn has_anchor(se: &SessionEvents) -> bool {
    se.events
        .iter()
        .any(|e| matches!(&e.kind, EventKind::Usage(u) if u.input == 7 && u.output == 3))
}

fn file_of(client: Client, lines: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
    let mut out = anchor(client).into_bytes();
    out.push(b'\n');
    for line in lines {
        out.extend(line);
        out.push(b'\n');
    }
    out
}

/// Every JSON pointer into `v`, without the root.
fn pointers(v: &Value, prefix: &str, out: &mut Vec<String>) {
    let children: Vec<(String, &Value)> = match v {
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        let pointer = format!("{prefix}/{}", key.replace('~', "~0").replace('/', "~1"));
        out.push(pointer.clone());
        pointers(child, &pointer, out);
    }
}

/// Replaces the field at one pointer, or removes it (`None`).
fn mutate(v: &mut Value, at: Index, new: Option<Value>) {
    let mut all = Vec::new();
    pointers(v, "", &mut all);
    if all.is_empty() {
        return;
    }
    let pointer = &all[at.index(all.len())];
    if let Some(new) = new {
        if let Some(slot) = v.pointer_mut(pointer) {
            *slot = new;
        }
    } else if let Some((parent, key)) = pointer.rsplit_once('/')
        && let Some(Value::Object(o)) = v.pointer_mut(parent)
    {
        o.remove(&key.replace("~1", "/").replace("~0", "~"));
    }
}

fn arbitrary_lines(client: Client, values: &[Value]) {
    let junk = b"not json".to_vec();
    let lines = values.iter().map(|v| v.to_string().into_bytes());
    let se = read(client, &file_of(client, lines.chain([junk])));
    assert!(has_anchor(&se));
    assert!(!se.warnings.is_empty());
}

fn wrong_types(client: Client, changes: &[(Index, Index, Option<Value>)]) {
    let mut lines = templates(client);
    for (line, field, new) in changes {
        let i = line.index(lines.len());
        mutate(&mut lines[i], *field, new.clone());
    }
    let junk = b"not json".to_vec();
    let lines = lines.iter().map(|v| v.to_string().into_bytes());
    let se = read(client, &file_of(client, lines.chain([junk])));
    assert!(has_anchor(&se));
    assert!(!se.warnings.is_empty());
}

/// Cuts one line at any byte (a torn write followed by further lines), then the file at any byte
/// (a line still being written).
fn cut_lines(client: Client, line: Index, byte: Index, end: Index) {
    let mut lines: Vec<Vec<u8>> = templates(client)
        .iter()
        .map(|v| v.to_string().into_bytes())
        .collect();
    let i = line.index(lines.len());
    let cut = byte.index(lines[i].len());
    lines[i].truncate(cut);
    let file = file_of(client, lines);

    let se = read(client, &file);
    assert!(has_anchor(&se));
    // A non-empty part of an object is no JSON.
    assert_eq!(se.warnings.is_empty(), cut == 0, "{:?}", se.warnings);

    let first = anchor(client).len() + 1;
    let se = read(client, &file[..first + end.index(file.len() - first + 1)]);
    assert!(has_anchor(&se));
}

fn changes() -> impl Strategy<Value = Vec<(Index, Index, Option<Value>)>> {
    vec(
        (
            any::<Index>(),
            any::<Index>(),
            proptest::option::weighted(0.8, arbitrary_json()),
        ),
        1..12,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    fn claude_code_reads_arbitrary_json_lines(values in vec(arbitrary_json(), 0..12)) {
        arbitrary_lines(Client::ClaudeCode, &values);
    }

    #[test]
    fn copilot_cli_reads_arbitrary_json_lines(values in vec(arbitrary_json(), 0..12)) {
        arbitrary_lines(Client::CopilotCli, &values);
    }

    #[test]
    fn claude_code_reads_fields_of_the_wrong_type(changes in changes()) {
        wrong_types(Client::ClaudeCode, &changes);
    }

    #[test]
    fn copilot_cli_reads_fields_of_the_wrong_type(changes in changes()) {
        wrong_types(Client::CopilotCli, &changes);
    }

    #[test]
    fn claude_code_reads_lines_cut_at_any_byte(
        line in any::<Index>(), byte in any::<Index>(), end in any::<Index>()
    ) {
        cut_lines(Client::ClaudeCode, line, byte, end);
    }

    #[test]
    fn copilot_cli_reads_lines_cut_at_any_byte(
        line in any::<Index>(), byte in any::<Index>(), end in any::<Index>()
    ) {
        cut_lines(Client::CopilotCli, line, byte, end);
    }
}

#[test]
fn copilot_cli_reads_shutdown_totals_of_huge_numbers() {
    let line = json!({"type": "session.shutdown", "timestamp": "2026-10-01T10:00:00Z",
        "data": {"modelMetrics": {"model-a": {"usage": {"inputTokens": 5,
            "cacheReadTokens": u64::MAX, "cacheWriteTokens": 1}}}}});
    let se = read(Client::CopilotCli, format!("{line}\n").as_bytes());
    assert!(
        se.events
            .iter()
            .any(|e| matches!(&e.kind, EventKind::Usage(u) if u.input == 0))
    );
}
