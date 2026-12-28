//! GitHub Copilot CLI: `<copilot home>/session-state/<id>/events.jsonl` for
//! events, `<copilot home>/session-store.db` for per-request token usage.
//!
//! Only some sessions have rows in `assistant_usage_events`. For the others the
//! `session.usage_record` events (newer versions) carry the requests, and failing that the
//! `session.shutdown` event carries per-model totals, which are used instead.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::ops::Range;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{INVALID_UTF8, complete_lines};
use crate::adapter::{Adapter, AdapterError, Detection, SessionFilter, SessionIter};
use crate::commit::{commit_issue, delivered, insert_delivered};
use crate::env::Env;
use crate::files;
use crate::model::{
    AgentInfo, DeliveredKind, EventKind, Hook, PermissionPrompt, Session, SessionEvents,
    SkillInvoked, SkillTrigger, Source, ToolCall, ToolStatus, Usage, Warning,
};

pub struct CopilotCliAdapter;

pub(crate) fn copilot_home(env: &Env) -> PathBuf {
    env.var("COPILOT_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.home().join(".copilot"))
}

fn state_dir(env: &Env) -> PathBuf {
    copilot_home(env).join("session-state")
}

/// Event types that are known but carry nothing the analyzers need.
///
/// Newer versions of the CLI also write the requests into the event log: `session.usage_record` (one
/// per request, with the tokens, the model and the cost), `session.usage_checkpoint` (running totals)
/// and the `model.*` events of each model call. On real sessions the usage records matched the rows of
/// `session-store.db` request by request (the same tokens, cache read and cache write), so the store
/// stays the source and the records are read only for a session that has no rows in it (the store is
/// missing or was cleaned); reading both would count a request twice. They are known, not unknown: a
/// warning for them only made every session of a new CLI look broken.
const IGNORED: &[&str] = &[
    "abort",
    "model.captured_assignment_context",
    "model.message",
    "model.messages_snapshot",
    "model.model_call_started",
    "model.model_call_success",
    "model.response",
    "model.turn_ended",
    "model.turn_started",
    "session.auto_mode_resolved",
    "session.usage_checkpoint",
    "assistant.message",
    "assistant.turn_end",
    "assistant.turn_start",
    "session.context_changed",
    "session.error",
    "session.info",
    "session.mode_changed",
    "session.model_change",
    "session.permissions_changed",
    "session.plan_changed",
    "session.resume",
    "session.task_complete",
    "session.truncation",
    "session.warning",
    "session.compaction_start",
    "system.message",
    "system.notification",
    "tool.user_requested",
];

impl Adapter for CopilotCliAdapter {
    fn id(&self) -> Source {
        Source::CopilotCli
    }

    fn detect(&self, env: &Env) -> Detection {
        let dir = state_dir(env);
        if dir.is_dir() {
            Detection::found(vec![dir])
        } else {
            Detection::not_found(format!("{} does not exist", dir.display()))
        }
    }

    fn sessions<'a>(&'a self, env: &'a Env, filter: &'a SessionFilter) -> SessionIter<'a> {
        let dir = state_dir(env);
        let entries = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(source) => {
                return Box::new(std::iter::once(Err(AdapterError::Io { path: dir, source })));
            }
        };
        let mut files: Vec<(String, PathBuf)> = entries
            .filter_map(Result::ok)
            // The folder is named after the session, so a session filter needs no parsing.
            .filter(|e| {
                filter.session.is_empty()
                    || filter.session.iter().any(|id| e.file_name() == id.as_str())
            })
            .filter_map(|e| {
                let events = e.path().join("events.jsonl");
                events
                    .is_file()
                    .then(|| (e.file_name().to_string_lossy().into_owned(), events))
            })
            .filter(|(_, p)| !untouched_since(p, filter.since))
            .collect();
        files.sort();

        let store = copilot_home(env).join("session-store.db");
        let (mut usage, db_warning) = read_usage_rows(&store);
        let mut refs = read_refs(&store);
        let mut touched = read_session_files(&store);
        Box::new(files.into_iter().map(move |(id, path)| {
            let mut se = parse_session(
                &id,
                &path,
                usage.remove(&id).unwrap_or_default(),
                refs.remove(&id).unwrap_or_default(),
                touched.remove(&id).unwrap_or_default(),
            )?;
            if let Some(w) = &db_warning {
                se.warn(Warning::new(w.clone()));
            }
            Ok(se)
        }))
    }
}

/// A file last modified before `since` cannot contain newer events.
fn untouched_since(path: &Path, since: Option<Timestamp>) -> bool {
    let Some(since) = since else { return false };
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| Timestamp::try_from(t).ok())
        .is_some_and(|modified| modified < since)
}

struct UsageRow {
    at: Option<Timestamp>,
    usage: Usage,
}

const USAGE_COLUMNS: &[&str] = &[
    "session_id",
    "model",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_write_tokens",
    "reasoning_tokens",
    "created_at",
];

/// Per-request usage rows by session id. A missing database or table is not an
/// error (the shutdown totals are used then); a table with an unknown shape
/// yields a warning.
fn read_usage_rows(path: &Path) -> (HashMap<String, Vec<UsageRow>>, Option<String>) {
    let mut out: HashMap<String, Vec<UsageRow>> = HashMap::new();
    if !path.is_file() {
        return (out, None);
    }
    let conn = match Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => return (out, Some(format!("{}: {e}", path.display()))),
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    let have: Vec<String> = match conn.prepare("PRAGMA table_info(assistant_usage_events)") {
        Ok(mut s) => match s.query_map([], |r| r.get::<_, String>(1)) {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    if have.is_empty() {
        return (out, None);
    }
    if let Some(missing) = USAGE_COLUMNS.iter().find(|c| !have.iter().any(|h| h == *c)) {
        return (
            out,
            Some(format!(
                "{}: unsupported session-store schema, `assistant_usage_events` has no column \
                 `{missing}`; using session totals instead",
                path.display()
            )),
        );
    }
    let subagent_cols =
        have.iter().any(|c| c == "agent_id") && have.iter().any(|c| c == "parent_tool_call_id");
    let has = |c: &str| have.iter().any(|h| h == c);
    let sql = format!(
        "SELECT session_id, model, input_tokens, output_tokens, cache_read_tokens, \
         cache_write_tokens, reasoning_tokens, created_at, {}, {}, {}, {}, {} \
         FROM assistant_usage_events ORDER BY created_at, id",
        if subagent_cols {
            "(agent_id IS NOT NULL OR parent_tool_call_id IS NOT NULL)"
        } else {
            "0"
        },
        if has("request_multiplier") {
            "request_multiplier"
        } else {
            "NULL"
        },
        if has("initiator") {
            "initiator"
        } else {
            "NULL"
        },
        if has("parent_tool_call_id") {
            "parent_tool_call_id"
        } else {
            "NULL"
        },
        // Optional: stores of older CLI versions have no AI credits.
        if has("total_nano_aiu") {
            "total_nano_aiu"
        } else {
            "NULL"
        },
    );
    let result = conn.prepare(&sql).and_then(|mut stmt| {
        let rows = stmt.query_map([], |r| {
            let n = |i: usize| {
                r.get::<_, Option<i64>>(i)
                    .map(|v| v.unwrap_or(0).max(0) as u64)
            };
            let (input, cache_read, cache_write) = (n(2)?, n(4)?, n(5)?);
            Ok((
                r.get::<_, String>(0)?,
                UsageRow {
                    at: r.get::<_, Option<String>>(7)?.and_then(|s| parse_time(&s)),
                    usage: Usage {
                        model: r.get(1)?,
                        // The table reports the whole prompt in `input_tokens`.
                        input: input.saturating_sub(cache_read + cache_write),
                        output: n(3)?,
                        cache_read,
                        cache_write,
                        cache_write_1h: 0,
                        reasoning: n(6)?,
                        cost_usd: None,
                        measured: true,
                        subagent: r.get::<_, i64>(8)? != 0,
                        // Only requests the user started are charged; agent
                        // follow-ups ride along.
                        skill: None,
                        // The run is the `subagent.started` event with this tool call id.
                        agent: r.get::<_, Option<String>>(11)?.map(|id| AgentInfo {
                            agent_id: Some(id),
                            ..AgentInfo::default()
                        }),
                        premium_requests: r.get::<_, Option<f64>>(9)?.map(|m| {
                            match r.get::<_, Option<String>>(10).ok().flatten().as_deref() {
                                Some("user") | None => m,
                                Some(_) => 0.0,
                            }
                        }),
                        ai_credits: credits_from_nano(r.get::<_, Option<f64>>(12)?),
                    },
                },
            ))
        })?;
        Ok(rows.filter_map(Result::ok).collect::<Vec<_>>())
    });
    match result {
        Ok(rows) => {
            for (id, row) in rows {
                out.entry(id).or_default().push(row);
            }
            (out, None)
        }
        Err(e) => (out, Some(format!("{}: {e}", path.display()))),
    }
}

/// The commits and pull requests the store recorded per session (`session_refs` with `ref_type`
/// `commit` and `pr`), measured. Only the kind and the time are read, never the value (hash or
/// number). A missing database or table, and a row that cannot be read, are skipped without a
/// warning: the session falls back to its tool calls.
fn read_refs(path: &Path) -> HashMap<String, Vec<(Option<Timestamp>, DeliveredKind)>> {
    let mut out: HashMap<String, Vec<(Option<Timestamp>, DeliveredKind)>> = HashMap::new();
    if !path.is_file() {
        return out;
    }
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return out;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    let have: Vec<String> = match conn.prepare("PRAGMA table_info(session_refs)") {
        Ok(mut s) => match s.query_map([], |r| r.get::<_, String>(1)) {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    if ["session_id", "ref_type"]
        .iter()
        .any(|c| !have.iter().any(|h| h == c))
    {
        return out;
    }
    let created = if have.iter().any(|h| h == "created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT session_id, ref_type, {created} FROM session_refs \
         WHERE ref_type IN ('commit', 'pr') ORDER BY {created}, id"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return out;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    }) else {
        return out;
    };
    for (session, ref_type, at) in rows.filter_map(Result::ok) {
        let kind = match ref_type.as_str() {
            "commit" => DeliveredKind::Commit,
            "pr" => DeliveredKind::PullRequest,
            _ => continue,
        };
        out.entry(session)
            .or_default()
            .push((at.and_then(|s| parse_time(&s)), kind));
    }
    out
}

/// The files the store recorded per session (`session_files`), measured: the path and the time it
/// was first seen. Only these two columns are read, never a file. A missing database or table, and
/// a row that cannot be read, are skipped without a warning: the session falls back to its tool
/// calls.
fn read_session_files(path: &Path) -> HashMap<String, Vec<(Option<Timestamp>, String)>> {
    let mut out: HashMap<String, Vec<(Option<Timestamp>, String)>> = HashMap::new();
    if !path.is_file() {
        return out;
    }
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return out;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    let have: Vec<String> = match conn.prepare("PRAGMA table_info(session_files)") {
        Ok(mut s) => match s.query_map([], |r| r.get::<_, String>(1)) {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    if ["session_id", "file_path"]
        .iter()
        .any(|c| !have.iter().any(|h| h == c))
    {
        return out;
    }
    let seen = if have.iter().any(|h| h == "first_seen_at") {
        "first_seen_at"
    } else {
        "NULL"
    };
    let sql =
        format!("SELECT session_id, file_path, {seen} FROM session_files ORDER BY {seen}, rowid");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return out;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    }) else {
        return out;
    };
    for (session, file, at) in rows.filter_map(Result::ok) {
        if file.trim().is_empty() {
            continue;
        }
        out.entry(session)
            .or_default()
            .push((at.and_then(|s| parse_time(&s)), file));
    }
    out
}

/// RFC 3339, or SQLite's `YYYY-MM-DD HH:MM:SS` (UTC).
fn parse_time(s: &str) -> Option<Timestamp> {
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t);
    }
    format!("{}Z", s.replace(' ', "T")).parse().ok()
}

fn str_of<'v>(v: &'v Value, key: &str) -> Option<&'v str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// AI credits from nano AI units (`1e9` nano units are one credit). `None`, `0` and a negative or
/// non-finite value mean "no credits recorded" (requests from before the client billed in credits).
fn credits_from_nano(nano: Option<f64>) -> Option<f64> {
    nano.filter(|n| n.is_finite() && *n > 0.0)
        .map(|n| n / 1_000_000_000.0)
}

fn u64_of(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// A short, privacy-conscious description of a tool input: a path, pattern or
/// skill name; for shell commands only the program, never the arguments.
fn summarize(tool: &str, args: &Value) -> Option<String> {
    if tool == "bash" {
        return str_of(args, "command")?
            .split_whitespace()
            .next()
            .map(str::to_owned);
    }
    if tool == "task"
        && let Some(kind) = str_of(args, "agent_type")
    {
        return Some(kind.to_owned());
    }
    ["path", "file_path", "pattern", "skill", "name", "intent"]
        .iter()
        .find_map(|k| str_of(args, k))
        .map(|s| s.chars().take(80).collect())
}

fn parse_session(
    id: &str,
    path: &Path,
    rows: Vec<UsageRow>,
    refs: Vec<(Option<Timestamp>, DeliveredKind)>,
    stored_files: Vec<(Option<Timestamp>, String)>,
) -> Result<SessionEvents, AdapterError> {
    let io = |source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    };
    let file = File::open(path).map_err(io)?;
    let mut se = SessionEvents::new(Session::new(id, Source::CopilotCli));
    let mut pending: HashMap<String, (usize, Option<Timestamp>)> = HashMap::new();
    let mut hooks: HashMap<String, (usize, Option<Timestamp>)> = HashMap::new();
    let mut prompts: HashMap<String, (usize, Option<Timestamp>)> = HashMap::new();
    let mut unknown: BTreeMap<String, u64> = BTreeMap::new();
    let mut shutdowns: Vec<(Option<Timestamp>, Vec<Usage>)> = Vec::new();
    let mut records: Vec<UsageRow> = Vec::new();
    // `toolCallId` of a subagent -> index of its `AgentRun` event and the caller it names, if any.
    let mut runs: HashMap<String, (usize, Option<String>)> = HashMap::new();
    // Events read from a line that names a `parentToolCallId` (their index range and that id):
    // they belong to that run once it is known to be one.
    let mut ties: Vec<(Range<usize>, String)> = Vec::new();
    let mut open_tie: Option<(usize, String)> = None;
    // Shell calls that commit or open a pull request, by index of their `ToolCall`; used only when
    // the store has no refs for the session.
    let mut deliveries: Vec<(usize, DeliveredKind)> = Vec::new();
    let mut first: Option<Timestamp> = None;
    let mut last: Option<Timestamp> = None;
    let mut model: Option<String> = None;

    for line in complete_lines(file) {
        if let Some((start, parent)) = open_tie.take() {
            ties.push((start..se.events.len(), parent));
        }
        let (number, bytes) = line.map_err(io)?;
        let Ok(line) = std::str::from_utf8(&bytes) else {
            se.warn(Warning::new(INVALID_UTF8).at(format!("{}:{number}", path.display())));
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            se.warn(
                Warning::new("line with invalid JSON skipped")
                    .at(format!("{}:{number}", path.display())),
            );
            continue;
        };
        let at = str_of(&v, "timestamp").and_then(|s| s.parse::<Timestamp>().ok());
        first = first.or(at);
        last = last.max(at);
        let data = v.get("data").unwrap_or(&Value::Null);
        let Some(kind) = str_of(&v, "type") else {
            continue;
        };
        if kind != "subagent.started"
            && let Some(parent) = str_of(data, "parentToolCallId")
        {
            open_tie = Some((se.events.len(), parent.to_owned()));
        }
        match kind {
            "session.start" => {
                let ctx = data.get("context").unwrap_or(&Value::Null);
                se.session.project_dir = str_of(ctx, "cwd").map(PathBuf::from);
                se.session.branch = str_of(ctx, "branch").map(str::to_owned);
            }
            "user.message" => se.push(at, EventKind::UserTurn),
            "skill.invoked" => {
                let Some(name) = str_of(data, "name") else {
                    continue;
                };
                // Skills the user started by hand carry no trigger.
                let trigger = match str_of(data, "trigger") {
                    Some("agent-invoked") => SkillTrigger::Model,
                    _ => SkillTrigger::User,
                };
                // `subagent` stays false: the source does not mark loads inside a subagent.
                let mut ev = SkillInvoked::new(name, trigger);
                ev.path = str_of(data, "path").map(PathBuf::from);
                ev.content_bytes = data
                    .get("content")
                    .and_then(Value::as_str)
                    .map(|c| c.len() as u64);
                se.push(at, EventKind::SkillInvoked(ev));
            }
            "tool.execution_start" => {
                let name = str_of(data, "toolName").unwrap_or("unknown");
                let args = data.get("arguments").unwrap_or(&Value::Null);
                let call = ToolCall {
                    name: name.to_owned(),
                    input_summary: summarize(name, args),
                    status: ToolStatus::Unknown,
                    duration_ms: None,
                };
                let idx = se.events.len();
                se.push(at, EventKind::ToolCall(call));
                if let Some(call_id) = str_of(data, "toolCallId") {
                    pending.insert(call_id.to_owned(), (idx, at));
                }
                if let Some(kind) = files::event(Source::CopilotCli, name, args) {
                    se.push(at, kind);
                }
                if name == "bash"
                    && let Some(issue) = str_of(args, "command").and_then(commit_issue)
                {
                    se.push(at, EventKind::CommitIssue { issue });
                }
                if name == "bash"
                    && let Some(command) = str_of(args, "command")
                {
                    deliveries.extend(delivered(command).into_iter().map(|k| (idx, k)));
                }
            }
            "tool.execution_complete" => {
                if let Some(call_id) = str_of(data, "toolCallId")
                    && let Some((idx, started)) = pending.remove(call_id)
                    && let EventKind::ToolCall(call) = &mut se.events[idx].kind
                {
                    call.status = match data.get("success").and_then(Value::as_bool) {
                        Some(true) => ToolStatus::Ok,
                        Some(false) => ToolStatus::Error,
                        None => ToolStatus::Unknown,
                    };
                    call.duration_ms = match (started, at) {
                        (Some(s), Some(e)) => {
                            u64::try_from(e.as_millisecond() - s.as_millisecond()).ok()
                        }
                        _ => None,
                    };
                }
            }
            "hook.start" => {
                let idx = se.events.len();
                let hook = Hook {
                    kind: str_of(data, "hookType").unwrap_or("unknown").to_owned(),
                    success: None,
                    duration_ms: None,
                };
                se.push(at, EventKind::Hook(hook));
                if let Some(id) = str_of(data, "hookInvocationId") {
                    hooks.insert(id.to_owned(), (idx, at));
                }
            }
            "hook.end" => {
                if let Some(id) = str_of(data, "hookInvocationId")
                    && let Some((idx, started)) = hooks.remove(id)
                    && let EventKind::Hook(h) = &mut se.events[idx].kind
                {
                    h.success = data.get("success").and_then(Value::as_bool);
                    h.duration_ms = elapsed_ms(started, at);
                }
            }
            "permission.requested" => {
                let idx = se.events.len();
                se.push(
                    at,
                    EventKind::PermissionPrompt(PermissionPrompt { wait_ms: None }),
                );
                if let Some(id) = str_of(data, "requestId") {
                    prompts.insert(id.to_owned(), (idx, at));
                }
            }
            "permission.completed" => {
                if let Some(id) = str_of(data, "requestId")
                    && let Some((idx, started)) = prompts.remove(id)
                    && let EventKind::PermissionPrompt(p) = &mut se.events[idx].kind
                {
                    p.wait_ms = elapsed_ms(started, at);
                }
            }
            "subagent.started" => {
                let Some(call_id) = str_of(data, "toolCallId") else {
                    se.warn(
                        Warning::new("subagent.started without toolCallId; run skipped")
                            .at(path.display().to_string()),
                    );
                    continue;
                };
                let Some(started_at) = at else {
                    se.warn(
                        Warning::new("subagent.started without timestamp; run skipped")
                            .at(path.display().to_string()),
                    );
                    continue;
                };
                runs.insert(
                    call_id.to_owned(),
                    (
                        se.events.len(),
                        str_of(data, "parentToolCallId").map(str::to_owned),
                    ),
                );
                se.push(
                    at,
                    EventKind::AgentRun {
                        agent_id: call_id.to_owned(),
                        parent_agent_id: None,
                        tool_use_id: Some(call_id.to_owned()),
                        agent_type: str_of(data, "agentName").map(str::to_owned),
                        name: None,
                        description: str_of(data, "agentDisplayName").map(str::to_owned),
                        model: None,
                        depth: Some(1),
                        started_at,
                        ended_at: None,
                    },
                );
            }
            "subagent.completed" | "subagent.failed" => {
                if let Some(call_id) = str_of(data, "toolCallId")
                    && let Some((idx, _)) = runs.get(call_id)
                    && let EventKind::AgentRun { ended_at, .. } = &mut se.events[*idx].kind
                {
                    *ended_at = at;
                }
            }
            "session.compaction_complete" => se.push(at, EventKind::Compaction),
            "session.model_change" => {
                model = str_of(data, "newModel").map(str::to_owned).or(model);
            }
            "session.usage_record" => {
                if let Some(usage) = data.get("usage").and_then(record_usage) {
                    records.push(UsageRow { at, usage });
                }
            }
            "session.shutdown" => {
                model = str_of(data, "currentModel").map(str::to_owned).or(model);
                shutdowns.push((at, shutdown_usage(data)));
            }
            other if IGNORED.contains(&other) => {}
            other => *unknown.entry(other.to_owned()).or_default() += 1,
        }
    }

    if let Some((start, parent)) = open_tie.take() {
        ties.push((start..se.events.len(), parent));
    }
    link_runs(&mut se, &runs);
    tie_events(&mut se, &ties, &runs);

    // The client's own list of written files is measured and includes what only it names
    // (`apply_patch`); the tool calls stay as the estimated events, one per call.
    for (at, path) in stored_files {
        se.push(
            at,
            EventKind::FileTouched {
                path,
                write: true,
                measured: true,
            },
        );
    }

    // What the store recorded is measured and complete; without it the tool calls give a lower bound.
    if refs.is_empty() {
        insert_delivered(&mut se.events, deliveries);
    } else {
        for (at, kind) in refs {
            se.push(
                at,
                EventKind::Delivered {
                    kind,
                    measured: true,
                },
            );
        }
    }

    // Per-request rows when the store has them, else the usage records of the event log, else the
    // shutdown totals (which the records add up to, so they are not read as well).
    // All or nothing per session: a store that has only some of the rows of a session is used as it is.
    let rows = if rows.is_empty() { records } else { rows };
    if rows.is_empty() {
        for (at, usages) in shutdowns {
            for usage in usages {
                se.push(at, EventKind::Usage(usage));
            }
        }
    } else {
        for row in rows {
            // A request of a known run belongs to it (the store names the run by its tool call id).
            let agent_id = row
                .usage
                .agent
                .as_ref()
                .and_then(|a| a.agent_id.clone())
                .filter(|id| runs.contains_key(id));
            se.push_in(row.at, EventKind::Usage(row.usage), agent_id);
        }
    }
    if !unknown.is_empty() {
        let list: Vec<String> = unknown.iter().map(|(k, n)| format!("{k} ({n})")).collect();
        se.warn(
            Warning::new(format!("ignored unknown event types: {}", list.join(", ")))
                .at(path.display().to_string()),
        );
    }

    se.events.sort_by_key(|e| e.at);
    se.session.model = model.or_else(|| {
        se.events.iter().find_map(|e| match &e.kind {
            EventKind::Usage(u) => u.model.clone(),
            _ => None,
        })
    });
    se.session.started_at = first;
    se.session.ended_at = last;
    Ok(se)
}

/// A run that names a caller (`parentToolCallId`) that is another run is nested in it; a caller that
/// is not a run leaves the caller unknown. Without a named caller the main session started it.
fn link_runs(se: &mut SessionEvents, runs: &HashMap<String, (usize, Option<String>)>) {
    let depth_of = |id: &str| -> Option<u32> {
        let mut depth = 1;
        let mut cur = id;
        for _ in 0..64 {
            let (_, parent) = runs.get(cur)?;
            match parent {
                None => return Some(depth),
                Some(p) => {
                    cur = p.as_str();
                    depth += 1;
                }
            }
        }
        None
    };
    for (id, (idx, parent)) in runs {
        let Some(parent) = parent else { continue };
        let known = runs.contains_key(parent);
        let depth = if known { depth_of(id) } else { None };
        if let EventKind::AgentRun {
            parent_agent_id,
            depth: d,
            ..
        } = &mut se.events[*idx].kind
        {
            *parent_agent_id = known.then(|| parent.clone());
            *d = depth;
        }
    }
}

/// The events of a line that names a `parentToolCallId` belong to that run when it is one of the
/// session; a caller that is not a run (an ordinary tool call) leaves them with the main agent.
fn tie_events(
    se: &mut SessionEvents,
    ties: &[(Range<usize>, String)],
    runs: &HashMap<String, (usize, Option<String>)>,
) {
    for (range, parent) in ties {
        if !runs.contains_key(parent) {
            continue;
        }
        for e in &mut se.events[range.clone()] {
            e.agent_id = Some(parent.clone());
        }
    }
}

fn elapsed_ms(start: Option<Timestamp>, end: Option<Timestamp>) -> Option<u64> {
    let (s, e) = (start?, end?);
    u64::try_from(e.as_millisecond() - s.as_millisecond()).ok()
}

/// The request of a `session.usage_record`. Only the numbers are read, nothing of the messages.
/// `inputTokens` is the whole prompt. As in the store, only a request the user started is charged:
/// `cost` is the premium requests (the multiplier) for `initiator: user`, and 0 for agent follow-ups.
fn record_usage(u: &Value) -> Option<Usage> {
    let (input, cache_read, cache_write) = (
        u64_of(u, "inputTokens"),
        u64_of(u, "cacheReadTokens"),
        u64_of(u, "cacheWriteTokens"),
    );
    let output = u64_of(u, "outputTokens");
    if input == 0 && output == 0 && cache_read == 0 && cache_write == 0 {
        return None;
    }
    Some(Usage {
        model: str_of(u, "model").map(str::to_owned),
        input: input.saturating_sub(cache_read.saturating_add(cache_write)),
        output,
        cache_read,
        cache_write,
        cache_write_1h: 0,
        reasoning: u64_of(u, "reasoningTokens"),
        cost_usd: None,
        measured: true,
        // The records seen so far carry no agent fields, so this cannot be told apart.
        subagent: false,
        skill: None,
        agent: None,
        premium_requests: u.get("cost").and_then(Value::as_f64).map(|m| {
            match str_of(u, "initiator") {
                Some("user") | None => m,
                Some(_) => 0.0,
            }
        }),
        ai_credits: credits_from_nano(
            u.get("copilotUsage")
                .and_then(|c| c.get("totalNanoAiu"))
                .and_then(Value::as_f64),
        ),
    })
}

/// One usage record per model from the `session.shutdown` metrics.
fn shutdown_usage(data: &Value) -> Vec<Usage> {
    let Some(metrics) = data.get("modelMetrics").and_then(Value::as_object) else {
        return Vec::new();
    };
    metrics
        .iter()
        .map(|(model, m)| {
            let u = m.get("usage").unwrap_or(&Value::Null);
            let (input, cache_read, cache_write) = (
                u64_of(u, "inputTokens"),
                u64_of(u, "cacheReadTokens"),
                u64_of(u, "cacheWriteTokens"),
            );
            Usage {
                model: Some(model.clone()),
                // `inputTokens` includes the cached parts.
                input: input.saturating_sub(cache_read.saturating_add(cache_write)),
                output: u64_of(u, "outputTokens"),
                cache_read,
                cache_write,
                cache_write_1h: 0,
                reasoning: u64_of(u, "reasoningTokens"),
                cost_usd: None,
                measured: true,
                subagent: false,
                skill: None,
                agent: None,
                // `requests.cost` is the number of premium requests charged.
                premium_requests: m
                    .get("requests")
                    .and_then(|r| r.get("cost"))
                    .and_then(Value::as_f64),
                ai_credits: credits_from_nano(m.get("totalNanoAiu").and_then(Value::as_f64)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_and_rfc3339_times_parse() {
        assert!(parse_time("2026-07-15T04:04:38.004Z").is_some());
        assert_eq!(
            parse_time("2026-07-15 04:04:38"),
            parse_time("2026-07-15T04:04:38Z")
        );
        assert_eq!(parse_time("garbage"), None);
    }

    #[test]
    fn shell_arguments_are_never_summarized() {
        let args = serde_json::json!({"command": "curl -H secret https://e"});
        assert_eq!(summarize("bash", &args).as_deref(), Some("curl"));
    }
}
