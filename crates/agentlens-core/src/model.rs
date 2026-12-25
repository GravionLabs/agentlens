//! Normalized session and event types. Every adapter emits these; analyzers
//! only ever see these.
//!
//! Timestamps are [`jiff::Timestamp`] (UTC instants).

use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// The kind of data source a session was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Source {
    #[serde(rename = "claude-code")]
    ClaudeCode,
    #[serde(rename = "opencode")]
    OpenCode,
    #[serde(rename = "copilot-cli")]
    CopilotCli,
    #[serde(rename = "vscode-copilot")]
    VsCodeCopilot,
    #[serde(rename = "otel")]
    Otel,
}

impl Source {
    /// Stable identifier used on the command line and in reports.
    pub fn id(self) -> &'static str {
        match self {
            Source::ClaudeCode => "claude-code",
            Source::OpenCode => "opencode",
            Source::CopilotCli => "copilot-cli",
            Source::VsCodeCopilot => "vscode-copilot",
            Source::Otel => "otel",
        }
    }

    /// Parses the identifier returned by [`Source::id`].
    pub fn from_id(id: &str) -> Option<Source> {
        [
            Source::ClaudeCode,
            Source::OpenCode,
            Source::CopilotCli,
            Source::VsCodeCopilot,
            Source::Otel,
        ]
        .into_iter()
        .find(|s| s.id() == id)
    }
}

/// One coding-agent session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub source: Source,
    /// The main repository when the session ran in a git worktree of it.
    pub project_dir: Option<PathBuf>,
    /// The worktree the session ran in, if `project_dir` was resolved from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_dir: Option<PathBuf>,
    pub branch: Option<String>,
    /// The main model, if the client records one.
    pub model: Option<String>,
    pub started_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,
}

impl Session {
    pub fn new(id: impl Into<String>, source: Source) -> Self {
        Session {
            id: id.into(),
            source,
            project_dir: None,
            worktree_dir: None,
            branch: None,
            model: None,
            started_at: None,
            ended_at: None,
        }
    }
}

/// A non-fatal problem found while reading a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub message: String,
    /// Where it happened, e.g. `file.jsonl:42`.
    pub location: Option<String>,
}

impl Warning {
    pub fn new(message: impl Into<String>) -> Self {
        Warning {
            message: message.into(),
            location: None,
        }
    }

    pub fn at(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }
}

/// A session together with its events (in the order they happened) and the
/// warnings collected while reading it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionEvents {
    pub session: Session,
    pub events: Vec<Event>,
    pub warnings: Vec<Warning>,
}

impl SessionEvents {
    pub fn new(session: Session) -> Self {
        SessionEvents {
            session,
            events: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Adds an event of the main agent (or of a source that does not name the run).
    pub fn push(&mut self, at: Option<Timestamp>, kind: EventKind) {
        self.events.push(Event::new(at, kind));
    }

    /// Adds an event that happened in the run `agent_id` (see [`EventKind::AgentRun`]); `None`
    /// is the main agent, as [`SessionEvents::push`].
    pub fn push_in(&mut self, at: Option<Timestamp>, kind: EventKind, agent_id: Option<String>) {
        self.events.push(Event { at, kind, agent_id });
    }

    pub fn warn(&mut self, warning: Warning) {
        self.warnings.push(warning);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: Option<Timestamp>,
    pub kind: EventKind,
    /// The run the event happened in: the `agent_id` of an [`EventKind::AgentRun`] of the same
    /// session. `None` is the main agent, or a source that does not tie the event to a run (never
    /// a guess). An `AgentRun` itself carries none; its caller is `parent_agent_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
}

impl Event {
    /// An event of the main agent (or of a source that does not name the run).
    pub fn new(at: Option<Timestamp>, kind: EventKind) -> Self {
        Event {
            at,
            kind,
            agent_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EventKind {
    /// The user sent a message; starts a new turn.
    UserTurn,
    ToolCall(ToolCall),
    SkillInvoked(SkillInvoked),
    /// A tool call read or searched the files of a skill, or ran a script in its folder, without
    /// loading the skill. Only the skill name is kept (taken from the path), never the call.
    SkillFileUse(String),
    /// A tool call edited or wrote a file in the folder of a skill. Only the skill name is kept. A
    /// session that works on a skill is not a session that uses it.
    SkillFileEdit(String),
    Usage(Usage),
    /// The context was compacted; earlier content no longer counts as carried.
    Compaction,
    /// The user cleared the context (`/clear` in Claude Code). Claude Code starts a new transcript for
    /// it, so the event normally sits at the start of the new session: that session is a fresh start.
    Clear,
    /// Static content the client put into the context (not conversation).
    ContextItem(ContextItem),
    /// A hook the client ran.
    Hook(Hook),
    /// The client asked the user for permission.
    PermissionPrompt(PermissionPrompt),
    /// A tool call ran `git commit -m` with a message that refers to an issue (`Closes #12`,
    /// `Refs #12`, `(#12)`). Only the number is kept, never the message.
    CommitIssue {
        issue: u32,
    },
    /// The session delivered a result: a commit or a pull request. Only the kind is kept, never a
    /// message, hash, title or number. `measured` is true when the client recorded it (the store of
    /// Copilot CLI), false when it was derived from a tool call that ran `git commit` or
    /// `gh pr create` and did not fail: a lower bound.
    Delivered {
        kind: DeliveredKind,
        measured: bool,
    },
    /// One file access of a tool call or of the client's own list of touched files: the full path
    /// (never cut, never the content), whether the file was written (edited or created) or only
    /// read, and `measured`: true when the client recorded it in its own list (the
    /// `session_files` table of Copilot CLI), false when it was read from a tool call, which is a
    /// lower bound (a file changed by a shell command is not seen). One event per tool call, so a
    /// file that was edited three times has three events.
    FileTouched {
        path: String,
        write: bool,
        measured: bool,
    },
    /// One run of an agent (a subagent, a forked skill or a workflow run) and what ties it to its
    /// caller. `parent_agent_id: None` with `depth: Some(1)` means the main session called it;
    /// `depth: None` means the caller is unknown (never a guess).
    AgentRun {
        agent_id: String,
        parent_agent_id: Option<String>,
        /// The `tool_use` of the caller that started the run.
        tool_use_id: Option<String>,
        /// For example `general-purpose`, `workflow-subagent` or `workflow`.
        agent_type: Option<String>,
        /// The skill of a forked skill.
        name: Option<String>,
        description: Option<String>,
        model: Option<String>,
        depth: Option<u32>,
        started_at: Timestamp,
        ended_at: Option<Timestamp>,
    },
}

/// What a session delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveredKind {
    Commit,
    PullRequest,
}

/// A hook run. Only the type and outcome are kept, never its input or command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hook {
    /// The hook type as the client names it, e.g. `postToolUse`.
    pub kind: String,
    /// `None` if the run never reported an outcome.
    pub success: Option<bool>,
    pub duration_ms: Option<u64>,
}

/// A permission prompt and how long the user took to answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionPrompt {
    /// `None` if the prompt was never answered in the recorded session.
    pub wait_ms: Option<u64>,
}

/// What kind of static content a [`ContextItem`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContextKind {
    /// Names of tools the client lists without their full definition.
    ToolListing,
    /// A full tool definition that entered the context.
    ToolDefinition,
    /// Instructions an MCP server contributes.
    McpInstructions,
    /// The list of available subagents.
    AgentListing,
    /// The list of available skills (name and description).
    SkillListing,
    /// The client's system prompt (without tools and instruction files).
    SystemPrompt,
    /// An instruction file such as `CLAUDE.md`.
    InstructionFile,
}

/// A piece of static context. Only the size is kept, never the content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    pub kind: ContextKind,
    /// Tool name, MCP server, agent type or file path, if known.
    pub name: Option<String>,
    pub bytes: u64,
    /// Token count the client reported for the item; used instead of an
    /// estimate from `bytes` when present.
    #[serde(default)]
    pub tokens: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolStatus {
    Ok,
    Error,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub name: String,
    /// Short, privacy-conscious summary of the input (e.g. a file path), never the full input.
    pub input_summary: Option<String>,
    pub status: ToolStatus,
    pub duration_ms: Option<u64>,
}

/// How a skill was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillTrigger {
    /// The model called the skill tool by itself.
    Model,
    /// The user typed the skill as a command.
    User,
    /// Another skill started it.
    Nested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInvoked {
    pub name: String,
    pub trigger: SkillTrigger,
    pub path: Option<PathBuf>,
    /// Size of the content the client put into the context, if known.
    pub content_bytes: Option<u64>,
    /// Estimated tokens of that content (never measured), if known.
    pub content_tokens: Option<u64>,
    /// The load happened in a subagent, not in the main agent.
    #[serde(default)]
    pub subagent: bool,
}

impl SkillInvoked {
    pub fn new(name: impl Into<String>, trigger: SkillTrigger) -> Self {
        SkillInvoked {
            name: name.into(),
            trigger,
            path: None,
            content_bytes: None,
            content_tokens: None,
            subagent: false,
        }
    }
}

/// Token usage of one model request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub model: Option<String>,
    /// Input tokens that were not served from the cache.
    pub input: u64,
    /// Output tokens. For Claude Code this already includes the reasoning tokens.
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// The part of `cache_write` written with the 1-hour cache lifetime (Claude Code reports the split);
    /// 0 where the client does not say. Tells the CacheExpiry finding which lifetime a session had.
    #[serde(default)]
    pub cache_write_1h: u64,
    /// Informational; see the adapter for whether it is a part of `output` or separate.
    pub reasoning: u64,
    pub cost_usd: Option<f64>,
    /// `true` if the client reported these numbers, `false` if they are estimated.
    pub measured: bool,
    /// The request was made by a subagent.
    pub subagent: bool,
    /// Premium requests the client charged for this request (GitHub Copilot).
    /// A count against a plan allowance, never money.
    #[serde(default)]
    pub premium_requests: Option<f64>,
    /// AI credits the client charged for this request (GitHub Copilot CLI,
    /// `total_nano_aiu` / 1e9). Measured, its own unit: never USD and never
    /// added to a USD value. `None` when the client recorded none (absent,
    /// `NULL` or `0`).
    #[serde(default)]
    pub ai_credits: Option<f64>,
    /// The skill the client attributes this request to (OpenTelemetry
    /// `skill.name`), if it reports one.
    #[serde(default)]
    pub skill: Option<String>,
    /// The subagent that made the request, if the client describes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentInfo>,
}

/// What a client says about a subagent (Claude Code `.meta.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    /// The run this request belongs to (see [`EventKind::AgentRun`]).
    #[serde(default)]
    pub agent_id: Option<String>,
    /// For example `workflow-subagent`.
    pub agent_type: Option<String>,
    /// The label the agent was started with, for example `implement #12`.
    pub description: Option<String>,
    /// The workflow phase of a workflow subagent.
    pub workflow_phase: Option<String>,
}

impl Usage {
    /// Everything the request sent to the model, cached or not.
    pub fn total_input(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }
}

impl Default for Usage {
    fn default() -> Self {
        Usage {
            model: None,
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            cache_write_1h: 0,
            reasoning: 0,
            cost_usd: None,
            measured: true,
            subagent: false,
            premium_requests: None,
            ai_credits: None,
            skill: None,
            agent: None,
        }
    }
}

/// How the memory of a [`ResourceSample`] was counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryKind {
    /// Proportional set size: a shared page counts with the share of each process.
    Pss,
    /// Resident set size: a shared page counts in full for each process.
    Rss,
}

/// What ties a [`ResourceSample`] to its session (ADR 0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SampleTie {
    /// The sample names the session.
    SessionId,
    /// The sample names no session; exactly one session ran in its working directory at that time.
    /// A heuristic: every value of such a sample is estimated.
    DirectoryAndTime,
}

/// CPU time of the interval a sample stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuTime {
    pub millis: u64,
    /// Always `false` today: it is derived from the CPU load and the sample interval.
    pub measured: bool,
}

/// One of the largest processes of a [`ResourceSample`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceProcess {
    /// The program only, never its arguments or its directory.
    pub program: String,
    pub memory_bytes: u64,
    pub memory_kind: MemoryKind,
    /// Percent of one core.
    pub cpu_percent: f64,
    /// CPU time of this process over the sample interval.
    pub cpu_time: CpuTime,
}

/// Memory and CPU of the processes of one agent session at one instant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceSample {
    pub at: Timestamp,
    /// The client of the session.
    pub source: Source,
    pub session_id: String,
    pub tie: SampleTie,
    pub memory_bytes: u64,
    pub memory_kind: MemoryKind,
    /// Percent of one core.
    pub cpu_percent: f64,
    /// `true` for the memory and CPU load of a sample tied by session id; `false` (estimated)
    /// when the session was matched by directory and time.
    pub measured: bool,
    pub cpu_time: CpuTime,
    /// The largest processes by memory, largest first (poimen keeps three).
    pub processes: Vec<ResourceProcess>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_events_round_trip_through_json() {
        let mut s = Session::new("s1", Source::ClaudeCode);
        s.project_dir = Some("/work/demo".into());
        s.started_at = Some("2026-10-01T10:00:00Z".parse().unwrap());
        let mut se = SessionEvents::new(s);
        se.push(None, EventKind::UserTurn);
        se.push(
            Some("2026-10-01T10:00:05Z".parse().unwrap()),
            EventKind::SkillInvoked(SkillInvoked::new("demo", SkillTrigger::Model)),
        );
        se.push(
            None,
            EventKind::ToolCall(ToolCall {
                name: "Read".into(),
                input_summary: Some("src/main.rs".into()),
                status: ToolStatus::Ok,
                duration_ms: Some(12),
            }),
        );
        se.push(
            None,
            EventKind::Usage(Usage {
                input: 10,
                output: 5,
                ..Usage::default()
            }),
        );
        se.push(None, EventKind::Compaction);
        se.push(None, EventKind::Clear);
        se.warn(Warning::new("bad line").at("a.jsonl:3"));

        let json = serde_json::to_string(&se).unwrap();
        let back: SessionEvents = serde_json::from_str(&json).unwrap();
        assert_eq!(back, se);
    }

    #[test]
    fn serialized_source_matches_its_id() {
        for s in [
            Source::ClaudeCode,
            Source::OpenCode,
            Source::CopilotCli,
            Source::VsCodeCopilot,
            Source::Otel,
        ] {
            assert_eq!(
                serde_json::to_string(&s).unwrap(),
                format!("\"{}\"", s.id())
            );
        }
    }

    #[test]
    fn source_ids_round_trip() {
        for s in [
            Source::ClaudeCode,
            Source::OpenCode,
            Source::CopilotCli,
            Source::VsCodeCopilot,
            Source::Otel,
        ] {
            assert_eq!(Source::from_id(s.id()), Some(s));
        }
        assert_eq!(Source::from_id("nope"), None);
    }

    #[test]
    fn total_input_includes_cache() {
        let u = Usage {
            input: 1,
            cache_read: 10,
            cache_write: 100,
            ..Usage::default()
        };
        assert_eq!(u.total_input(), 111);
    }
}
