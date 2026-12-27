//! Writes a synthetic Claude Code home of a known size, for the scan benchmark
//! (`benches/scan.rs` includes this file) and its test.

use std::fs;
use std::io;
use std::path::Path;

use jiff::Timestamp;
use serde_json::{Value, json};

/// The size of a generated history.
#[derive(Debug, Clone, Copy)]
pub struct HomeSpec {
    pub sessions: usize,
    /// Requests of the main transcript of each session, and of each of its subagent transcripts.
    pub requests: usize,
    /// Subagent transcripts per session.
    pub subagents: usize,
}

/// Writes `<home>/.claude/projects/...` and returns the bytes written.
pub fn write_claude_home(home: &Path, spec: HomeSpec) -> io::Result<u64> {
    let mut bytes = 0;
    let mut write = |path: &Path, text: String| {
        bytes += text.len() as u64;
        fs::write(path, text)
    };
    for s in 0..spec.sessions {
        let id = format!("gen-{s:06}");
        let project = home.join(format!(".claude/projects/-work-gen-{}", s % 10));
        fs::create_dir_all(&project)?;
        write(
            &project.join(format!("{id}.jsonl")),
            transcript(s, &id, spec.requests),
        )?;
        if spec.subagents == 0 {
            continue;
        }
        let dir = project.join(&id).join("subagents");
        fs::create_dir_all(&dir)?;
        for a in 0..spec.subagents {
            let agent = format!("{id}-{a}");
            write(
                &dir.join(format!("agent-{agent}.jsonl")),
                transcript(s, &agent, spec.requests),
            )?;
            write(
                &dir.join(format!("agent-{agent}.meta.json")),
                json!({"agentType": "explore", "description": "synthetic run", "spawnDepth": 1})
                    .to_string(),
            )?;
        }
    }
    Ok(bytes)
}

/// A prompt, a tool call and its result per request; `key` keeps the ids apart.
fn transcript(session: usize, key: &str, requests: usize) -> String {
    let filler = "synthetic filler text. ".repeat(12);
    let start = 1_790_000_000 + session as i64 * 3_600;
    let project = format!("/work/gen-{}", session % 10);
    let mut out = String::new();
    for r in 0..requests {
        let at = |offset: i64| {
            Timestamp::from_second(start + r as i64 * 10 + offset)
                .map(|t| t.to_string())
                .unwrap_or_default()
        };
        let line = |kind: &str, offset: i64, message: Value| {
            json!({"type": kind, "timestamp": at(offset), "cwd": project, "gitBranch": "main",
                   "requestId": format!("req-{key}-{r}"), "message": message})
        };
        let tool = format!("tool-{key}-{r}");
        for v in [
            line("user", 0, json!({"role": "user", "content": filler})),
            line(
                "assistant",
                1,
                json!({"id": format!("msg-{key}-{r}"), "model": "claude-sonnet-4-5",
                    "content": [{"type": "text", "text": filler},
                        {"type": "tool_use", "id": tool, "name": "Read",
                         "input": {"file_path": format!("{project}/src/file_{r}.rs")}}],
                    "usage": {"input_tokens": 100 + r, "output_tokens": 50,
                        "cache_read_input_tokens": 1_000, "cache_creation_input_tokens": 200}}),
            ),
            line(
                "user",
                2,
                json!({"role": "user", "content":
                    [{"type": "tool_result", "tool_use_id": tool, "content": filler}]}),
            ),
        ] {
            out.push_str(&v.to_string());
            out.push('\n');
        }
    }
    out
}
