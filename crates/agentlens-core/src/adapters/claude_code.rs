//! Claude Code: `<config dir>/projects/<slug>/<session>.jsonl`, plus subagent
//! transcripts in `<slug>/<session>/subagents/*.jsonl` and
//! `subagents/workflows/<run>/*.jsonl` (with a `.meta.json` next to each).
//!
//! The format is not documented; the parser only relies on a handful of fields
//! and skips everything it does not understand.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_json::Value;

use super::{INVALID_UTF8, complete_lines};
use crate::adapter::{Adapter, AdapterError, Detection, SessionFilter, SessionIter};
use crate::commit::{commit_issue, delivered, insert_delivered};
use crate::env::Env;
use crate::files;
use crate::model::{
    AgentInfo, ContextItem, ContextKind, DeliveredKind, Event, EventKind, Session, SessionEvents,
    SkillInvoked, SkillTrigger, Source, ToolCall, ToolStatus, Usage, Warning,
};

/// Slash commands that control the client itself and never load a skill. Checked on 2026-12-26 for
/// Claude Code 2.1.358 against its commands reference (<https://code.claude.com/docs/en/commands>) and
/// local transcripts; names of older clients stay. Commands the client also offers to the model as
/// skills (`/init`, `/review`, `/security-review`, `/schedule`, the bundled skills) are not listed.
/// A newer built-in command is still no load as long as the client injects nothing for it.
const BUILTIN_COMMANDS: &[&str] = &[
    "access",
    "add-dir",
    "advisor",
    "agents",
    "allowed-tools",
    "android",
    "app",
    "artifacts",
    "auto-mode-setup",
    "autocompact",
    "autofix-pr",
    "background",
    "bashes",
    "bg",
    "big-bets",
    "branch",
    "btw",
    "buddy",
    "bug",
    "cd",
    "changelog",
    "checkpoint",
    "chrome",
    "clear",
    "color",
    "compact",
    "config",
    "context",
    "continue",
    "copy",
    "cost",
    "desktop",
    "diff",
    "doctor",
    "effort",
    "exit",
    "export",
    "extra-usage",
    "fast",
    "feedback",
    "focus",
    "fork",
    "goal",
    "heapdump",
    "help",
    "hooks",
    "ide",
    "import",
    "insights",
    "install-github-app",
    "install-slack-app",
    "ios",
    "keybindings",
    "list-agents",
    "login",
    "logout",
    "mcp",
    "memory",
    "mobile",
    "model",
    "new",
    "notifications",
    "output-style",
    "passes",
    "peers",
    "permissions",
    "plan",
    "plugin",
    "powerup",
    "privacy-settings",
    "project",
    "quit",
    "radio",
    "rate-limit-options",
    "rc",
    "recap",
    "release-notes",
    "reload-plugins",
    "reload-skills",
    "remote-control",
    "remote-env",
    "rename",
    "reset",
    "restart",
    "resume",
    "rewind",
    "sandbox",
    "scroll-speed",
    "settings",
    "setup-bedrock",
    "setup-vertex",
    "share",
    "skill-doctor",
    "skills",
    "stats",
    "status",
    "statusline",
    "stickers",
    "stop",
    "subtask",
    "tags",
    "tasks",
    "team-onboarding",
    "teleport",
    "terminal-setup",
    "theme",
    "todos",
    "tp",
    "tui",
    "ultrareview",
    "undo",
    "update",
    "upgrade",
    "usage",
    "usage-credits",
    "vim",
    "voice",
    "web-setup",
    "workflows",
];

pub struct ClaudeCodeAdapter;

pub(crate) fn claude_home(env: &Env) -> PathBuf {
    env.var("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.home().join(".claude"))
}

fn projects_dir(env: &Env) -> PathBuf {
    env.var("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.home().join(".claude"))
        .join("projects")
}

impl Adapter for ClaudeCodeAdapter {
    fn id(&self) -> Source {
        Source::ClaudeCode
    }

    fn detect(&self, env: &Env) -> Detection {
        let dir = projects_dir(env);
        if dir.is_dir() {
            Detection::found(vec![dir])
        } else {
            Detection::not_found(format!("{} does not exist", dir.display()))
        }
    }

    fn sessions<'a>(&'a self, env: &'a Env, filter: &'a SessionFilter) -> SessionIter<'a> {
        let files = match discover(&projects_dir(env), filter) {
            Ok(files) => files,
            Err(e) => return Box::new(std::iter::once(Err(e))),
        };
        // One summary for the whole scan, counted over the sessions that were kept.
        let parsed = dedupe(parse_all(&files));
        let missing: usize = parsed
            .iter()
            .filter_map(|r| r.as_ref().ok())
            .map(|(_, m)| m)
            .sum();
        let mut results: Vec<Result<SessionEvents, AdapterError>> =
            parsed.into_iter().map(|r| r.map(|(se, _)| se)).collect();
        if missing > 0
            && let Some(Ok(se)) = results.iter_mut().find(|r| r.is_ok())
        {
            se.warnings.push(Warning::new(format!(
                "{missing} subagent transcripts have no meta file (older Claude Code); their runs have no caller or depth"
            )));
        }
        Box::new(
            results
                .into_iter()
                .filter(|r| !matches!(r, Ok(se) if se.events.is_empty() && se.warnings.is_empty())),
        )
    }
}

type Parsed = Result<(SessionEvents, usize), AdapterError>;

/// The same session can sit under two project directories (a moved or renamed
/// project, a resumed session). It is one session: the copy with the most events
/// is kept (the first one on a tie).
fn dedupe(results: Vec<Parsed>) -> Vec<Parsed> {
    let mut best: HashMap<String, (usize, usize)> = HashMap::new();
    for (i, r) in results.iter().enumerate() {
        if let Ok((se, _)) = r {
            let events = se.events.len();
            let entry = best.entry(se.session.id.clone()).or_insert((i, events));
            if events > entry.1 {
                *entry = (i, events);
            }
        }
    }
    results
        .into_iter()
        .enumerate()
        .filter(|(i, r)| match r {
            Ok((se, _)) => best[&se.session.id].0 == *i,
            Err(_) => true,
        })
        .map(|(_, r)| r)
        .collect()
}

/// Parses the session files on all cores; the order of `files` is kept.
fn parse_all(files: &[SessionFile]) -> Vec<Parsed> {
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(files.len().max(1));
    if workers <= 1 {
        return files
            .iter()
            .map(|f| parse_session(&f.path, &f.subagents))
            .collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut slots: Vec<Option<Parsed>> = (0..files.len()).map(|_| None).collect();
    let results = std::sync::Mutex::new(&mut slots);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    let parsed = parse_session(&f.path, &f.subagents);
                    results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(parsed);
                }
            });
        }
    });
    slots.into_iter().flatten().collect()
}

struct SessionFile {
    path: PathBuf,
    subagents: Vec<PathBuf>,
}

fn io_err(path: &Path, source: std::io::Error) -> AdapterError {
    AdapterError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Subagent transcripts: directly under `subagents/` and in the run folders
/// of `subagents/workflows/<run>/`.
fn subagent_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = jsonl_files(dir);
    let Ok(rd) = fs::read_dir(dir.join("workflows")) else {
        return files;
    };
    let mut runs: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    runs.sort();
    for run in runs {
        files.extend(jsonl_files(&run));
    }
    files
}

/// The keys of `agent-<id>.meta.json` that are read; nothing else (never `worktreePath` or prompts).
#[derive(Default)]
struct AgentMeta {
    agent_type: Option<String>,
    name: Option<String>,
    description: Option<String>,
    model: Option<String>,
    parent_agent_id: Option<String>,
    spawn_depth: Option<u32>,
    tool_use_id: Option<String>,
    workflow_phase: Option<String>,
}

/// Why an `agent-<id>.meta.json` could not be read. A missing file is expected from older
/// Claude Code versions: it is counted and summarized once per scan. The others are warned
/// per file.
enum MetaError {
    Missing,
    Unreadable(String),
}

/// Reads `agent-<id>.meta.json` next to a subagent transcript.
fn read_agent_meta(path: &Path) -> Result<AgentMeta, MetaError> {
    let file = path.with_extension("meta.json");
    let text = fs::read_to_string(&file).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            MetaError::Missing
        } else {
            MetaError::Unreadable(format!("no readable agent meta file: {e}"))
        }
    })?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| MetaError::Unreadable(format!("invalid agent meta: {e}")))?;
    let own = |key| str_of(&v, key).map(str::to_owned);
    Ok(AgentMeta {
        agent_type: own("agentType"),
        name: own("name"),
        description: own("description"),
        model: own("model"),
        parent_agent_id: own("parentAgentId"),
        spawn_depth: v
            .get("spawnDepth")
            .and_then(Value::as_u64)
            .and_then(|d| u32::try_from(d).ok()),
        tool_use_id: own("toolUseId"),
        workflow_phase: own("workflowPhase"),
    })
}

/// A subagent transcript sits in a run folder `subagents/workflows/<run>/`; returns the run id.
fn workflow_run_of(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    (dir.parent()?.file_name()? == "workflows")
        .then(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))?
}

fn agent_id_of(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    stem.strip_prefix("agent-")
        .map_or(stem.clone(), str::to_owned)
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    files
}

fn discover(projects: &Path, filter: &SessionFilter) -> Result<Vec<SessionFile>, AdapterError> {
    let mut slugs: Vec<PathBuf> = fs::read_dir(projects)
        .map_err(|e| io_err(projects, e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    slugs.sort();
    let mut out = Vec::new();
    for slug in slugs {
        for path in jsonl_files(&slug) {
            // The file is named after the session, so a session filter needs no parsing.
            if !filter.session.is_empty()
                && !path
                    .file_stem()
                    .is_some_and(|s| filter.session.iter().any(|id| s == id.as_str()))
            {
                continue;
            }
            // A subagent can write for longer than the period while the main transcript waits:
            // a session is left out only if none of its transcripts was modified since `since`.
            let old = untouched_since(&path, filter.since);
            let stem = path.file_stem().map(PathBuf::from).unwrap_or_default();
            let subagents = subagent_files(&slug.join(stem).join("subagents"));
            if old && subagents.iter().all(|f| untouched_since(f, filter.since)) {
                continue;
            }
            out.push(SessionFile { path, subagents });
        }
    }
    Ok(out)
}

/// A file last modified before `since` cannot contain newer events.
pub(crate) fn untouched_since(path: &Path, since: Option<Timestamp>) -> bool {
    let Some(since) = since else { return false };
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| Timestamp::try_from(t).ok())
        .is_some_and(|modified| modified < since)
}

#[derive(Default)]
struct Meta {
    cwd: Option<String>,
    branch: Option<String>,
    model: Option<String>,
    first: Option<Timestamp>,
    last: Option<Timestamp>,
    /// Time range of the transcript being read (reset for each subagent transcript).
    file_first: Option<Timestamp>,
    file_last: Option<Timestamp>,
}

impl Meta {
    fn seen_at(&mut self, ts: Timestamp) {
        self.file_first = Some(self.file_first.map_or(ts, |f| f.min(ts)));
        self.file_last = Some(self.file_last.map_or(ts, |l| l.max(ts)));
        self.first = Some(self.first.map_or(ts, |f| f.min(ts)));
        self.last = Some(self.last.map_or(ts, |l| l.max(ts)));
    }
}

/// Reads one session: the main transcript and its subagent transcripts. Also returns the
/// number of subagent transcripts without a meta file, so the scan can summarize them once.
pub fn parse_session(
    path: &Path,
    subagents: &[PathBuf],
) -> Result<(SessionEvents, usize), AdapterError> {
    let id = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut warnings = Vec::new();
    let mut meta = Meta::default();
    let mut events = Vec::new();
    parse_file(path, None, &mut events, &mut warnings, &mut meta)?;
    // Workflow run id -> (earliest start, latest end) over its subagents.
    let mut workflows: BTreeMap<String, (Timestamp, Timestamp)> = BTreeMap::new();
    let mut missing_meta = 0usize;
    for sub in subagents {
        let agent_id = agent_id_of(sub);
        let run = workflow_run_of(sub);
        let file = sub
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let raw = match read_agent_meta(sub) {
            Ok(m) => Some(m),
            Err(MetaError::Missing) => {
                missing_meta += 1;
                None
            }
            Err(MetaError::Unreadable(e)) => {
                let meta_file = sub.with_extension("meta.json");
                let name = meta_file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                warnings.push(Warning::new(e).at(name));
                None
            }
        };
        let m = raw.as_ref();
        let (parent_agent_id, depth) = if let Some(run) = &run {
            (Some(run.clone()), Some(2))
        } else if let Some(m) = m {
            match (&m.parent_agent_id, m.spawn_depth) {
                (None, None) => (None, Some(1)),
                (parent, depth) => (parent.clone(), depth),
            }
        } else {
            (None, None)
        };
        let info = AgentInfo {
            agent_id: Some(agent_id.clone()),
            agent_type: m.and_then(|m| m.agent_type.clone()),
            description: m.and_then(|m| m.description.clone()),
            workflow_phase: m.and_then(|m| m.workflow_phase.clone()),
        };
        let mut sub_events = Vec::new();
        meta.file_first = None;
        meta.file_last = None;
        match parse_file(sub, Some(info), &mut sub_events, &mut warnings, &mut meta) {
            Ok(()) => {
                if let (Some(first), Some(last)) = (meta.file_first, meta.file_last) {
                    if let Some(run) = run {
                        let w = workflows.entry(run).or_insert((first, last));
                        w.0 = w.0.min(first);
                        w.1 = w.1.max(last);
                    }
                    sub_events.push(Event {
                        agent_id: None,
                        at: Some(first),
                        kind: EventKind::AgentRun {
                            agent_id,
                            parent_agent_id,
                            tool_use_id: m.and_then(|m| m.tool_use_id.clone()),
                            agent_type: m.and_then(|m| m.agent_type.clone()),
                            name: m.and_then(|m| m.name.clone()),
                            description: m.and_then(|m| m.description.clone()),
                            model: m.and_then(|m| m.model.clone()),
                            depth,
                            started_at: first,
                            ended_at: Some(last),
                        },
                    });
                } else {
                    warnings.push(
                        Warning::new("subagent transcript without timestamps; run skipped")
                            .at(file),
                    );
                    // No run is emitted, so its events cannot name one.
                    for e in &mut sub_events {
                        e.agent_id = None;
                    }
                }
                events.append(&mut sub_events);
            }
            Err(e) => warnings.push(Warning::new(e.to_string())),
        }
    }
    for (run, (first, last)) in workflows {
        events.push(Event {
            agent_id: None,
            at: Some(first),
            kind: EventKind::AgentRun {
                agent_id: run,
                parent_agent_id: None,
                tool_use_id: None,
                agent_type: Some("workflow".to_owned()),
                name: None,
                description: None,
                model: None,
                depth: Some(1),
                started_at: first,
                ended_at: Some(last),
            },
        });
    }
    // Interleave subagent events by time, but only if that is well defined.
    if !subagents.is_empty() && events.iter().all(|e| e.at.is_some()) {
        events.sort_by_key(|e| e.at);
    }
    let mut session = Session::new(id, Source::ClaudeCode);
    session.project_dir = meta.cwd.map(PathBuf::from);
    session.branch = meta.branch;
    session.model = meta.model;
    session.started_at = meta.first;
    session.ended_at = meta.last;
    Ok((
        SessionEvents {
            session,
            events,
            warnings,
        },
        missing_meta,
    ))
}

struct Parser<'a> {
    file: String,
    force_subagent: bool,
    agent: Option<AgentInfo>,
    events: &'a mut Vec<Event>,
    warnings: &'a mut Vec<Warning>,
    meta: &'a mut Meta,
    /// `message.id:requestId` -> index of its `Usage` event.
    usage_idx: HashMap<String, usize>,
    /// `tool_use` id -> (index of its `ToolCall`, start time).
    tool_idx: HashMap<String, (usize, Option<Timestamp>)>,
    /// `tool_use` id -> index of its `SkillInvoked`.
    skill_idx: HashMap<String, usize>,
    /// A typed command and its time, a skill load only once the client injects content for it.
    pending_slash: Option<(Option<Timestamp>, SkillInvoked)>,
    /// Shell calls that commit or open a pull request, by index of their `ToolCall`; checked for a
    /// failed result once the file is read.
    deliveries: Vec<(usize, DeliveredKind)>,
}

fn parse_file(
    path: &Path,
    agent: Option<AgentInfo>,
    events: &mut Vec<Event>,
    warnings: &mut Vec<Warning>,
    meta: &mut Meta,
) -> Result<(), AdapterError> {
    let file = File::open(path).map_err(|e| io_err(path, e))?;
    let mut p = Parser {
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        force_subagent: agent.is_some(),
        agent,
        events,
        warnings,
        meta,
        usage_idx: HashMap::new(),
        tool_idx: HashMap::new(),
        skill_idx: HashMap::new(),
        pending_slash: None,
        deliveries: Vec::new(),
    };
    for line in complete_lines(file) {
        let (number, bytes) = line.map_err(|e| io_err(path, e))?;
        let Ok(line) = std::str::from_utf8(&bytes) else {
            p.warnings
                .push(Warning::new(INVALID_UTF8).at(format!("{}:{number}", p.file)));
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(v) => p.line(&v),
            Err(e) => p.warnings.push(
                Warning::new(format!("invalid JSON: {e}")).at(format!("{}:{number}", p.file)),
            ),
        }
    }
    let deliveries = std::mem::take(&mut p.deliveries);
    insert_delivered(p.events, deliveries);
    Ok(())
}

fn str_of<'v>(v: &'v Value, key: &str) -> Option<&'v str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn u64_of(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// All text of a message `content` (a string or an array of blocks).
fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

impl Parser<'_> {
    fn push(&mut self, at: Option<Timestamp>, kind: EventKind) -> usize {
        let agent_id = self.agent.as_ref().and_then(|a| a.agent_id.clone());
        self.events.push(Event { at, kind, agent_id });
        self.events.len() - 1
    }

    fn line(&mut self, v: &Value) {
        let at = str_of(v, "timestamp").and_then(|s| s.parse::<Timestamp>().ok());
        if let Some(ts) = at {
            self.meta.seen_at(ts);
        }
        if self.meta.cwd.is_none() {
            self.meta.cwd = str_of(v, "cwd").map(str::to_owned);
        }
        if self.meta.branch.is_none() {
            self.meta.branch = str_of(v, "gitBranch")
                .filter(|b| *b != "HEAD")
                .map(str::to_owned);
        }
        let subagent =
            self.force_subagent || v.get("isSidechain").and_then(Value::as_bool) == Some(true);
        match str_of(v, "type") {
            Some("assistant") => self.assistant(v, at, subagent),
            Some("user") => self.user(v, at, subagent),
            Some("attachment") if !subagent => {
                if let Some(a) = v.get("attachment") {
                    self.attachment(a, at);
                }
            }
            // The client answered a command itself.
            Some("system") if str_of(v, "subtype") == Some("local_command") => {
                self.pending_slash = None;
            }
            Some("system") if str_of(v, "subtype") == Some("compact_boundary") && !subagent => {
                self.push(at, EventKind::Compaction);
            }
            _ => {}
        }
    }

    fn context(
        &mut self,
        at: Option<Timestamp>,
        kind: ContextKind,
        name: Option<&str>,
        bytes: usize,
    ) {
        self.push(
            at,
            EventKind::ContextItem(ContextItem {
                kind,
                name: name.map(str::to_owned),
                bytes: bytes as u64,
                tokens: None,
            }),
        );
    }

    /// Attachments announce static context. Only names and sizes are read.
    fn attachment(&mut self, a: &Value, at: Option<Timestamp>) {
        let list = |key: &str| a.get(key).and_then(Value::as_array);
        let len = |v: &Value| v.as_str().map_or_else(|| v.to_string().len(), str::len);
        match str_of(a, "type") {
            Some("deferred_tools_delta") => {
                let names = list("addedNames").map(Vec::as_slice).unwrap_or_default();
                let lines = list("addedLines").map(Vec::as_slice).unwrap_or_default();
                for (i, name) in names.iter().enumerate() {
                    let bytes = lines.get(i).map_or(0, len);
                    self.context(at, ContextKind::ToolListing, name.as_str(), bytes);
                }
                for d in list("surfacedDefinitions")
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                {
                    let bytes = d.get("definition").map_or(0, len);
                    self.context(at, ContextKind::ToolDefinition, str_of(d, "name"), bytes);
                }
            }
            Some("mcp_instructions_delta") => {
                let names = list("addedNames").map(Vec::as_slice).unwrap_or_default();
                let blocks = list("addedBlocks").map(Vec::as_slice).unwrap_or_default();
                for (i, block) in blocks.iter().enumerate() {
                    let name = names.get(i).and_then(Value::as_str);
                    self.context(at, ContextKind::McpInstructions, name, len(block));
                }
            }
            Some("agent_listing_delta") => {
                let names = list("addedTypes").map(Vec::as_slice).unwrap_or_default();
                let lines = list("addedLines").map(Vec::as_slice).unwrap_or_default();
                for (i, line) in lines.iter().enumerate() {
                    let name = names.get(i).and_then(Value::as_str);
                    self.context(at, ContextKind::AgentListing, name, len(line));
                }
            }
            Some("skill_listing") => {
                let bytes = a.get("content").map_or(0, len);
                self.context(at, ContextKind::SkillListing, None, bytes);
            }
            Some("instructions") => {
                for f in list("files").map(Vec::as_slice).unwrap_or_default() {
                    let bytes = f.get("content").map_or(0, len);
                    self.context(at, ContextKind::InstructionFile, str_of(f, "path"), bytes);
                }
            }
            Some("nested_memory") => {
                let bytes = a.get("content").map_or(0, len);
                self.context(at, ContextKind::InstructionFile, str_of(a, "path"), bytes);
            }
            _ => {}
        }
    }

    fn assistant(&mut self, v: &Value, at: Option<Timestamp>, subagent: bool) {
        // Injected content comes before the answer: a command still waiting loaded nothing.
        self.pending_slash = None;
        let Some(msg) = v.get("message") else { return };
        let model = str_of(msg, "model").map(str::to_owned);
        if let Some(usage) = msg.get("usage").filter(|u| u.is_object())
            && model.as_deref() != Some("<synthetic>")
        {
            if self.meta.model.is_none() && !subagent {
                self.meta.model = model.clone();
            }
            self.usage(msg, v, usage, model, at, subagent);
        }
        let Some(blocks) = msg.get("content").and_then(Value::as_array) else {
            return;
        };
        for block in blocks {
            if str_of(block, "type") != Some("tool_use") {
                continue;
            }
            let name = str_of(block, "name").unwrap_or("unknown").to_owned();
            let input = block.get("input").unwrap_or(&Value::Null);
            let call = ToolCall {
                input_summary: summarize(&name, input),
                name: name.clone(),
                status: ToolStatus::Unknown,
                duration_ms: None,
            };
            let idx = self.push(at, EventKind::ToolCall(call));
            let tool_id = str_of(block, "id").map(str::to_owned);
            if let Some(id) = &tool_id {
                self.tool_idx.insert(id.clone(), (idx, at));
            }
            if name == "Bash"
                && let Some(issue) = str_of(input, "command").and_then(commit_issue)
            {
                self.push(at, EventKind::CommitIssue { issue });
            }
            if name == "Bash"
                && let Some(command) = str_of(input, "command")
            {
                self.deliveries
                    .extend(delivered(command).into_iter().map(|k| (idx, k)));
            }
            if let Some(kind) = files::event(Source::ClaudeCode, &name, input) {
                self.push(at, kind);
            }
            for skill in skill_folders_touched(&name, input) {
                self.push(at, EventKind::SkillFileUse(skill));
            }
            for skill in skill_folders_edited(&name, input) {
                self.push(at, EventKind::SkillFileEdit(skill));
            }
            if name == "Skill"
                && let Some(skill) = str_of(input, "skill")
            {
                let mut load = SkillInvoked::new(skill, SkillTrigger::Model);
                load.subagent = subagent;
                let i = self.push(at, EventKind::SkillInvoked(load));
                if let Some(id) = tool_id {
                    self.skill_idx.insert(id, i);
                }
            }
        }
    }

    /// One API response is spread over several lines that repeat the same
    /// `usage`; count it once, keeping the largest values (streaming updates).
    fn usage(
        &mut self,
        msg: &Value,
        line: &Value,
        usage: &Value,
        model: Option<String>,
        at: Option<Timestamp>,
        subagent: bool,
    ) {
        let new = Usage {
            model,
            input: u64_of(usage, "input_tokens"),
            output: u64_of(usage, "output_tokens"),
            cache_read: u64_of(usage, "cache_read_input_tokens"),
            cache_write: u64_of(usage, "cache_creation_input_tokens"),
            // Claude Code splits the write by lifetime; a record without the split wrote 5-minute tokens.
            cache_write_1h: usage
                .get("cache_creation")
                .map_or(0, |c| u64_of(c, "ephemeral_1h_input_tokens")),
            reasoning: usage
                .get("output_tokens_details")
                .map_or(0, |d| u64_of(d, "thinking_tokens")),
            cost_usd: None,
            measured: true,
            subagent,
            premium_requests: None,
            ai_credits: None,
            skill: None,
            agent: self.agent.clone(),
        };
        let key =
            str_of(msg, "id").map(|m| format!("{m}:{}", str_of(line, "requestId").unwrap_or("")));
        if let Some(&i) = key.as_ref().and_then(|k| self.usage_idx.get(k))
            && let EventKind::Usage(old) = &mut self.events[i].kind
        {
            old.input = old.input.max(new.input);
            old.output = old.output.max(new.output);
            old.cache_read = old.cache_read.max(new.cache_read);
            old.cache_write = old.cache_write.max(new.cache_write);
            old.cache_write_1h = old.cache_write_1h.max(new.cache_write_1h);
            old.reasoning = old.reasoning.max(new.reasoning);
            return;
        }
        let i = self.push(at, EventKind::Usage(new));
        if let Some(k) = key {
            self.usage_idx.insert(k, i);
        }
    }

    fn user(&mut self, v: &Value, at: Option<Timestamp>, subagent: bool) {
        if v.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let content = v
            .get("message")
            .and_then(|m| m.get("content"))
            .unwrap_or(&Value::Null);
        let is_meta = v.get("isMeta").and_then(Value::as_bool) == Some(true);
        if let Some(blocks) = content.as_array() {
            for b in blocks
                .iter()
                .filter(|b| str_of(b, "type") == Some("tool_result"))
            {
                self.tool_result(b, at);
            }
        }
        let text = text_of(content);
        if is_meta {
            self.meta_message(v, &text);
            return;
        }
        let trimmed = text.trim_start();
        if trimmed.starts_with("<local-command-") {
            // The output of a command the client ran itself.
            self.pending_slash = None;
            return;
        }
        if trimmed.is_empty() {
            return;
        }
        if let Some(command) = command_name(trimmed) {
            if !subagent {
                self.push(at, EventKind::UserTurn);
                // A `/clear` opens a new transcript: the event sits at its start.
                if command == "clear" {
                    self.push(at, EventKind::Clear);
                }
            }
            self.pending_slash = (!BUILTIN_COMMANDS.contains(&command)).then(|| {
                let mut load = SkillInvoked::new(command, SkillTrigger::User);
                load.subagent = subagent;
                (at, load)
            });
            return;
        }
        self.pending_slash = None;
        if !subagent {
            self.push(at, EventKind::UserTurn);
        }
    }

    fn tool_result(&mut self, block: &Value, at: Option<Timestamp>) {
        let Some((idx, started)) =
            str_of(block, "tool_use_id").and_then(|id| self.tool_idx.get(id).copied())
        else {
            return;
        };
        if let EventKind::ToolCall(call) = &mut self.events[idx].kind {
            let failed = block.get("is_error").and_then(Value::as_bool) == Some(true);
            call.status = if failed {
                ToolStatus::Error
            } else {
                ToolStatus::Ok
            };
            if let (Some(s), Some(e)) = (started, at) {
                call.duration_ms = u64::try_from(e.as_millisecond() - s.as_millisecond()).ok();
            }
        }
    }

    /// A meta message carries the text the client injected, e.g. a skill body.
    fn meta_message(&mut self, v: &Value, text: &str) {
        if text.trim_start().starts_with("<local-command-") {
            return;
        }
        let called = str_of(v, "sourceToolUseID").and_then(|id| self.skill_idx.get(id).copied());
        if let Some(i) = called {
            if let EventKind::SkillInvoked(skill) = &mut self.events[i].kind {
                injected(skill, text);
            }
        } else if !text.is_empty()
            && let Some((at, mut skill)) = self.pending_slash.take()
        {
            injected(&mut skill, text);
            self.push(at, EventKind::SkillInvoked(skill));
        }
    }
}

/// Takes the size and the folder of a skill from the text the client injected for it.
fn injected(skill: &mut SkillInvoked, text: &str) {
    skill.content_bytes = Some(text.len() as u64);
    skill.path = text
        .lines()
        .find_map(|l| l.strip_prefix("Base directory for this skill: "))
        .map(|p| PathBuf::from(p.trim()));
}

/// The names after `skills/` in a piece of text: `.../skills/<name>/...` or `skills/<name>`. A word that
/// only ends in `skills` (`myskills/x`) is no folder, and a bare `skills/` names nothing.
fn skill_names_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("skills/") {
        let start = from + found;
        from = start + "skills/".len();
        let before = text[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        let name: String = text[from..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        if !name.is_empty() && name != "." && name != ".." && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Programs that run the file they are given: `bash <path>`, `python3 <path>`, ...
const INTERPRETERS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "python",
    "python3",
    "node",
    "deno",
    "bun",
    "pwsh",
    "powershell",
    "ruby",
    "perl",
    "uv",
    "npx",
    "tsx",
    "source",
    ".",
    "dotnet",
];

/// The skills whose scripts a shell command runs: a path in a skill's folder given to an interpreter, or
/// run as a program. Listing, copying, printing, searching or committing files there is looking after
/// the skill and does not count.
fn skills_run_by(command: &str) -> Vec<String> {
    let mut names = Vec::new();
    for segment in command.split(['\n', ';', '|', '&']) {
        let mut words = segment
            .split_whitespace()
            .map(|w| w.trim_matches(['"', '\'']));
        let mut first = words.next();
        // `FOO=1 sudo time ./run.sh`
        while first.is_some_and(|w| {
            (w.contains('=') && !w.contains('/')) || matches!(w, "sudo" | "time" | "env" | "exec")
        }) {
            first = words.next();
        }
        let Some(first) = first else { continue };
        let program = first.rsplit('/').next().unwrap_or(first);
        let candidates: Vec<&str> = if INTERPRETERS.contains(&program) {
            words.collect()
        } else {
            vec![first]
        };
        for word in candidates {
            for name in skill_names_in(word) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// The skills whose folder a tool call reads or searches, or whose script it runs. Only the name is
/// returned; nothing else of the call is kept. A folder called `skills` in some other project matches
/// too, so the analysis counts only names it knows as installed skills.
fn skill_folders_touched(tool: &str, input: &Value) -> Vec<String> {
    let fields: &[&str] = match tool {
        "Read" => &["file_path"],
        "Glob" => &["pattern", "path"],
        "Grep" => &["path", "glob"],
        "Bash" => {
            return str_of(input, "command")
                .map(skills_run_by)
                .unwrap_or_default();
        }
        _ => return Vec::new(),
    };
    let mut names = Vec::new();
    for field in fields {
        for name in str_of(input, field).map(skill_names_in).unwrap_or_default() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// The skills whose files a tool call edits or writes.
fn skill_folders_edited(tool: &str, input: &Value) -> Vec<String> {
    match tool {
        "Edit" | "Write" | "MultiEdit" => str_of(input, "file_path")
            .map(skill_names_in)
            .unwrap_or_default(),
        "NotebookEdit" => str_of(input, "notebook_path")
            .map(skill_names_in)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The name of a typed slash command: `<command-name>/foo</command-name>` -> `foo`. A built-in command
/// starts with the name tag; a command that runs a skill or a prompt starts with the message tag
/// (`<command-message>foo</command-message>`, then the name, then the arguments), so the name is looked
/// for in the tags at the start of the text, in whatever order they come.
fn command_name(text: &str) -> Option<&str> {
    if !text.starts_with("<command-") {
        return None;
    }
    let rest = &text[text.find("<command-name>")? + "<command-name>".len()..];
    let name = rest.split("</command-name>").next()?;
    Some(name.trim().trim_start_matches('/')).filter(|n| !n.is_empty())
}

/// A short, privacy-conscious description of a tool input: a path, pattern or
/// skill name; for shell commands only the program, never the arguments.
fn summarize(tool: &str, input: &Value) -> Option<String> {
    if tool == "Bash" {
        return str_of(input, "command")?
            .split_whitespace()
            .next()
            .map(str::to_owned);
    }
    if matches!(tool, "Agent" | "Task")
        && let Some(kind) = str_of(input, "subagent_type")
    {
        return Some(kind.to_owned());
    }
    [
        "file_path",
        "path",
        "notebook_path",
        "pattern",
        "skill",
        "description",
    ]
    .iter()
    .find_map(|k| str_of(input, k))
    .map(|s| s.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reading_and_running_in_a_skill_folder_names_the_skill() {
        let touched = |tool: &str, input: Value| skill_folders_touched(tool, &input);
        assert_eq!(
            touched(
                "Read",
                json!({"file_path": "/home/u/.claude/skills/ng-developer/SKILL.md"})
            ),
            ["ng-developer"]
        );
        assert_eq!(
            touched("Glob", json!({"pattern": "skills/ts-test/**/*.md"})),
            ["ts-test"]
        );
        assert_eq!(
            touched(
                "Grep",
                json!({"path": "/p/.claude/skills/a", "pattern": "x"})
            ),
            ["a"]
        );
        // A script run by an interpreter, by its path, or with a variable set in front.
        for command in [
            "bash ~/.claude/skills/github-issue/scripts/x.sh --issue 3",
            "python3 -u ./.claude/skills/github-issue/run.py",
            "FOO=1 sh \"$HOME/.claude/skills/github-issue/x.sh\"",
            "~/.claude/skills/github-issue/scripts/x.sh arg",
            "cd /p && bash skills/github-issue/x.sh | tee out",
        ] {
            assert_eq!(
                touched("Bash", json!({"command": command})),
                ["github-issue"],
                "{command}"
            );
        }
    }

    #[test]
    fn looking_after_a_skill_is_not_using_it() {
        // Listing, printing, copying, searching, committing and removing are maintenance.
        for command in [
            "ls ~/.claude/skills/a/",
            "cat skills/a/SKILL.md",
            "cp -r ~/.claude/skills/a /tmp/a",
            "git add .claude/skills/a && git commit -m x",
            "grep -rn foo ~/.claude/skills/a",
            "rm -rf skills/a",
            "echo skills/a",
        ] {
            assert!(
                skill_folders_touched("Bash", &json!({"command": command})).is_empty(),
                "{command}"
            );
        }
        // Editing is not a use, and the other tools name nothing.
        for tool in ["Edit", "Write", "Task", "WebFetch"] {
            assert!(
                skill_folders_touched(tool, &json!({"file_path": "/h/.claude/skills/x/SKILL.md"}))
                    .is_empty(),
                "{tool}"
            );
        }
        // A listing of the whole folder, or a word that only ends in `skills`, names no skill.
        assert!(
            skill_folders_touched("Read", &json!({"file_path": "/h/.claude/skills/"})).is_empty()
        );
        assert!(skill_folders_touched("Glob", &json!({"pattern": "myskills/x"})).is_empty());
        // The same skill twice in one call is one name.
        assert_eq!(
            skill_folders_touched(
                "Glob",
                &json!({"pattern": "skills/a/x", "path": "skills/a/y"})
            ),
            ["a"]
        );
    }

    #[test]
    fn writing_in_a_skill_folder_names_the_skill_as_edited() {
        let edited = |tool: &str, input: Value| skill_folders_edited(tool, &input);
        for tool in ["Edit", "Write", "MultiEdit"] {
            assert_eq!(
                edited(tool, json!({"file_path": "/h/.claude/skills/a/SKILL.md"})),
                ["a"],
                "{tool}"
            );
        }
        assert_eq!(
            edited(
                "NotebookEdit",
                json!({"notebook_path": "/h/.claude/skills/b/n.ipynb"})
            ),
            ["b"]
        );
        assert!(edited("Read", json!({"file_path": "/h/.claude/skills/a/SKILL.md"})).is_empty());
    }

    #[test]
    fn command_name_is_extracted() {
        assert_eq!(
            command_name("<command-name>/orch</command-name>\n<command-message>x"),
            Some("orch")
        );
        assert_eq!(command_name("hello"), None);
    }

    #[test]
    fn a_command_that_runs_a_skill_starts_with_the_message_tag() {
        // What Claude Code writes for a typed skill: the message, the name, then the arguments.
        let text = "<command-message>cliff-setup</command-message>\n<command-name>/cliff-setup</command-name>\n<command-args>0.8</command-args>";
        assert_eq!(command_name(text), Some("cliff-setup"));
        // A user who merely writes the tag later in a sentence typed no command.
        assert_eq!(command_name("see <command-name>/x</command-name>"), None);
        // A message tag without a name names nothing.
        assert_eq!(command_name("<command-message>x</command-message>"), None);
    }

    #[test]
    fn subagent_calls_are_summarized_by_agent_type() {
        let input = serde_json::json!({"subagent_type": "Explore", "description": "find things", "prompt": "secret"});
        assert_eq!(summarize("Agent", &input).as_deref(), Some("Explore"));
        assert_eq!(summarize("Other", &input).as_deref(), Some("find things"));
    }

    #[test]
    fn summary_never_contains_shell_arguments() {
        let input: Value =
            serde_json::json!({"command": "curl -H 'Authorization: secret' https://x"});
        assert_eq!(summarize("Bash", &input).as_deref(), Some("curl"));
        let input: Value = serde_json::json!({"file_path": "src/main.rs"});
        assert_eq!(summarize("Read", &input).as_deref(), Some("src/main.rs"));
    }
}
