# Sources

AgentLens reads the session files that the coding agents write themselves. It never writes to them (SQLite files are opened read-only), and a record it does not understand produces a warning and is skipped, never a failure. The JSON-lines files (Claude Code transcripts, Copilot CLI `events.jsonl`, OpenTelemetry exports and the samples of poimen) are read line by line: a last line without a newline, as a running session leaves it, is left out without a warning until it is complete, and a line that is not valid UTF-8 is skipped with a warning that names the file and the line. The operation log of VS Code Copilot (`chatSessions/*.jsonl`) leaves a half-written last line out too: a last line without a newline that is not valid JSON is skipped without a warning (one that is valid JSON is read), and any other line that cannot be read gives a warning for the whole session.

| Source ID        | Agent                      | Where it reads                                                                                                                                    |
| ---------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `claude-code`    | Claude Code                | the session files under `~/.claude/projects` (or `$CLAUDE_CONFIG_DIR`)                                                                            |
| `opencode`       | OpenCode                   | the SQLite database under `~/.local/share/opencode`, and the JSON files of versions before 1.2.0 under `storage/`; a session in both is counted once |
| `copilot-cli`    | GitHub Copilot CLI         | `~/.copilot/session-state` and the `session-store.db` next to it (or `$COPILOT_HOME`)                                                             |
| `vscode-copilot` | GitHub Copilot Chat in VS Code and VS Code Insiders | the `chatSessions` files in the user directory, including the `.jsonl` operation log                                              |

`agentlens scan` shows what was found and what it holds, with a reason where a source was not found.

## What each source reports

The clients differ in what they record, and AgentLens shows the difference instead of filling gaps:

- **Claude Code** reports tokens per request with the cache split, the static context the client adds to every request, tool calls with their outcome, subagents, compactions and the git branch. It is the only source that reports the static context, so `agentlens context` and the idle cost of `unused` depend on it.

  A typed `/name` is a skill load only when it is a skill or a custom command. A built-in command of the client (`/model`, `/effort`, ...) is told by its name in a list checked against Claude Code 2.1.358. Any other name counts only when the client injects content for it (the `isMeta` message with the skill text) before an answer or the next message, so a built-in command newer than the list is no load. A skill or command for which the client writes no such message is not counted either, and neither is a skill of your own that shares the name of a built-in command. Each typed command is a turn of the user.

  What ties a Claude Code run to its caller is the `agent-<id>.meta.json` next to each subagent transcript. AgentLens reads only its `agentType`, `name` (the skill of a forked skill), `description`, `model`, `parentAgentId`, `spawnDepth`, `toolUseId` and `workflowPhase`, never the worktree path or a prompt. A run with `spawnDepth` 1 and no parent was called by the main session; an older meta file without those keys counts as depth 1 when the transcript sits directly in `subagents/`. A workflow run (`subagents/workflows/<run>/`) is a run of its own at depth 1, and its subagents are at depth 2 under it. A missing or unreadable meta file gives a warning and a run whose caller is unknown, never a guess.

  Which events name their run: every event read from a subagent transcript (tool calls, skill loads, requests, files, commits) names the run of that transcript, also when its meta file is missing. The events of the main transcript name none. A transcript without timestamps gives no run, and its events name none either.

- **OpenCode** reports tokens per request and the cost it computed itself (shown as is).

  What ties an OpenCode run to its caller is `parent_id` in the `session` table: a session with a parent is a run of that parent. Its depth is the length of the `parent_id` chain (1 when the main session called it), and its start and end are the `time_created` and `time_updated` of the session. The requests of that session belong to the run. The agent type is the `agent` of the first user message of the session, when it has one. A parent chain that loops yields no run and no depth.

  Which events name their run: the tool calls, skill loads, files, commits and requests of a child session name the run of that session; the events of the root session name none.

- **Copilot CLI** reports tokens, premium requests and AI credits per request from `session-store.db` (`total_nano_aiu`, one credit is 1e9 nano units; `0` or `NULL`, as in the rows from before the client billed in credits, means none recorded, and a store without the column is read without credits); the credits are measured and are not USD (`session.usage_record` carries them as `usage.copilotUsage.totalNanoAiu` and `session.shutdown` as `totalNanoAiu` per model); a session without rows in the store is read from the `session.usage_record` events of newer versions (one per request, measured), and failing that from the session totals, which cannot be split per request. When both the store and the records exist, the store is used and the records are not counted again. The records carry no subagent marker as far as seen, so their requests count as main-agent requests. It also records hooks and permission prompts.

  What ties a Copilot CLI run to its caller is the `subagent.started`, `subagent.completed` and `subagent.failed` events: one run per `toolCallId`, with `agentName` as the agent type, `agentDisplayName` as the description and the event times as start and end (a run that never completes has no end). Without a named caller the main session started it (depth 1); a `parentToolCallId` that names another run nests it there, and one that names no run leaves the caller unknown. In the store, a row with a `parent_tool_call_id` belongs to the run with that id.

  Which events name their run: an event whose line carries a `parentToolCallId` that is a run (a tool call, a skill load, a hook or a permission prompt, as far as the client records the id there) names that run, and so do the files, commits and deliveries of such a tool call; a store row names the run of its `parent_tool_call_id`. An event without the id, or with one that names no run, stays with the main agent: the client does not tie it, and AgentLens does not guess from the times.

- **OpenTelemetry** exports of the Copilot CLI tie a run to its caller through the span tree: an `invoke_agent` span nested in another one is a run, its depth is the number of agent spans above it, its parent is the nearest agent span above that is a run itself (none when the main agent called it), and the `gen_ai.tool.call.id` of a tool span directly above it is the calling tool call. Requests (`chat` spans) inside it belong to the run.

  Which events name their run: `execute_tool` and `chat` spans name the run of the nearest `invoke_agent` span above them (the tool span that starts a run belongs to its caller). The Claude Code export has no agent spans, so its events name no run.

- **VS Code Copilot** reports prompt and completion tokens per request without a cache split, plus the share of system instructions and tool definitions in the prompt, which `agentlens context` uses as reported token counts. AgentLens reads no subagent runs from it, so no event names one.

A value a client does not record is `n/a`, never 0.

## Commits and pull requests

A session carries how many commits and pull requests it produced (`cost --by session`). Only the counts are kept, never a message, hash, title or number.

| Source | What it records |
| ------ | --------------- |
| Copilot CLI | **Measured.** The rows of `session_refs` in `session-store.db` with `ref_type` `commit` and `pr`; rows of other types (such as `issue`) are ignored and `checkpoints` are not read. A session with such rows does not also count its tool calls. A store without the table, and a session without rows in it, fall back to the tool calls, without a warning. |
| Claude Code, OpenCode (and Copilot CLI in the fallback) | **From tool calls, estimated (`~`).** Shell calls that run `git commit` or `gh pr create` and did not fail. `git commit --amend` and `--dry-run` are not a new commit; a `git commit` in an `&&` chain or a `$(…)` counts; `git log` and `gh pr view` count as nothing. A commit made by a script or outside the session is not seen, so the count is a lower bound. |
| VS Code Copilot, OpenTelemetry | **Not supported**: `n/a`, never 0. |

## Files of a session

A session carries how many distinct files it wrote and read (`flow --section growth`, `sessions`, the timeline header). Paths are compared in full and a file that was read and written counts in both. The counts are all that reaches a report: the paths stay in the normalized events (one event per tool call, so repeated writes of a file can be counted) and no file content is read.

| Source | Written | Read |
| ------ | ------- | ---- |
| Copilot CLI | **Measured** when the store has rows: the distinct `file_path` values of `session_files` in `session-store.db` (it also names the files of `apply_patch`). A store without the table, and a session without rows in it, fall back to the `edit` and `create` tool calls (`path`, estimated `~`), without a warning. | **From tool calls, estimated (`~`).** `view` (`path`); the store records written files only. |
| Claude Code | **From tool calls, estimated (`~`).** `Edit`, `Write` and `MultiEdit` (`file_path`), `NotebookEdit` (`notebook_path`). | **Estimated (`~`).** `Read` (`file_path`). |
| OpenCode | **From tool calls, estimated (`~`).** `edit` and `write` (`filePath`). | **Estimated (`~`).** `read` (`filePath`). |
| VS Code Copilot, OpenTelemetry | **Not supported**: `n/a`, never 0. | **Not supported**: `n/a`. |

A count from tool calls is a lower bound: a file changed by a shell command (`sed`, `git apply`, a formatter) is not seen.

## Last checked against real data

The client formats are partly undocumented and change with the clients. This table says which client version each adapter was last compared with on real files (key names, record types and versions only), when, and where the two differ. "Read" means read by AgentLens.

| Source | Client version checked | Date | Known differences |
| ------ | ---------------------- | ---- | ----------------- |
| `claude-code` | 2.1.346 installed; transcripts of 2.1.318 to 2.1.346 | 2026-12-12 | Only `assistant`, `user`, `attachment` and the `compact_boundary` system records are read. Not read: the request records (`api-request*`), `data-flow-records`, `cost-state` (the client's own cost), `pr-link` (pull requests are counted from tool calls), `queue-operation` and other state records; the attribution fields (`attributionSkill`, `attributionAgent`, `attributionMcpServer`); `usage.server_tool_use`, `speed` and `service_tier`; the attachments `deferred_tools_record`, `prompt_snapshot`, `environment`, `session_context` and the reminders. Not read from the subagent meta file: `requestShape`, `requestNonInteractive`, `isBuiltIn`, `pickedEffortModel`, `effort`, `finished`, `isFork`, `inWorkflowRun`, `spawnMode`, `revivedAt`, `stoppedByUser`, the model-choice keys and the worktree keys. Not read from the session folder: `agent-<id>.forked-skill*.json`, `workflows/<run>.json`, `subagents/model-calls/`. **Gaps:** task notifications, the input and output of `!` shell commands and interruption notes count as user turns; the `journal.jsonl` of a workflow run is read as a subagent transcript (see the warnings below). |
| `opencode`, database (1.2.0 and later) | 1.18.3 installed; sessions of 1.16.2 to 1.18.3 | 2026-12-12 | Not read: the newer `session` columns (`agent`, `cost`, `tokens_*`, `version`), the tables `session_message` (agent and model switches), `event` and `session_input`, the parts other than `tool`, `step-finish` and `compaction`, and message errors. **Gap:** the user messages OpenCode writes itself (for a compaction, or with synthetic text only) count as user turns. |
| `opencode`, `storage/` files (before 1.2.0) | not checked | 2026-12-12 | Not checked: no data of such a version at hand. |
| `copilot-cli` | 1.0.124 installed; sessions of 0.0.420 to 1.0.121 | 2026-12-12 | Not read: the `agentId` of the event envelope (runs are tied by `parentToolCallId`), the model, token and duration totals of `subagent.completed`, the token counts of compactions and the per-session `session.db`. **Gaps:** `user.message` events with a `source` (skill, autopilot, system, instruction) count as user turns; `skill.invoked` without a `trigger` (seen up to 1.0.40) counts as typed by the user, also when a `skill` tool call loaded it. |
| `vscode-copilot` | VS Code 1.149.1 with Copilot Chat 0.77.0 installed; sessions of Copilot Chat 0.31.3 to 0.64.1 | 2026-12-12 | Only the tool invocations of a response and the usage of a result are read. **Gaps:** subagent runs (`runSubagent`, `subAgentInvocationId`) are not read, and their tool calls count as the main agent's; a request with token counts only in `result.metadata` (no `result.usage`) has no usage. |
| OpenTelemetry export of Claude Code | not checked | 2026-12-12 | Not checked: no export at hand. |
| OpenTelemetry export of Copilot CLI | not checked | 2026-12-12 | Not checked: no export at hand, in particular none with a subagent run, so the nesting of `invoke_agent` spans is still [inferred](../telemetry.md). |
| OpenTelemetry export of VS Code Copilot | not checked | 2026-12-12 | Not checked: no export at hand. |

### Warnings a current scan still gives

`agentlens scan` of the checked data warns only for `claude-code`:

| Warning | Reason |
| ------- | ------ |
| `invalid JSON` at a line of a transcript | The line consists of NUL bytes: a write that was cut off. The line is skipped. |
| `invalid agent meta` and `subagent transcript without timestamps; run skipped` for the same `agent-<id>` | The meta file consists of NUL bytes and the transcript is empty, also a cut-off write. |
| `subagent transcript without timestamps; run skipped` for `journal.jsonl` | The journal of a workflow run is not a transcript; AgentLens reads it as one (gap above). Nothing is lost: the agents of the run have their own transcripts. |
| `subagent transcripts have no meta file (older Claude Code)` | Here the count is those same `journal.jsonl` files, not an older Claude Code. |

## Resource samples of poimen

[poimen](https://github.com/GravionLabs/poimen) writes the memory and CPU of each of its terminals to a [samples file](https://github.com/GravionLabs/poimen/blob/main/docs/protocol.md#resource-samples-file). [`agentlens resources`](analyses.md#resources) and the MCP tool `resources` show peak memory and CPU time per session, project, branch or issue from it, with the commands that used the most memory; the application shows them in its Resources view.

- **Location:** `resources.jsonl` and the older `resources.1.jsonl` in `$POIMEN_STATE_DIR`; else in `$XDG_STATE_HOME/poimen` (default `~/.local/state/poimen`), on Windows `%LOCALAPPDATA%\poimen-server`, and in the matching `-rc` directory of the rc channel. The files are never written to.
- **Kept per sample:** time, session, memory with its kind (PSS or RSS), CPU load, CPU time and the three largest processes, of each only the program name, never its arguments.
- **Measured or estimated:** memory and CPU load of a sample that names its session are measured. A sample without a session id is tied to the one session that ran in the same directory at that time, and is estimated. CPU time is always estimated (load times the 10 s interval).
- A missing file means no data. A line that cannot be read, an unknown format version and a sample that fits no single session are skipped with a warning.

## Adding an OpenTelemetry export

An [export](../telemetry.md) adds what the local files do not hold, such as the cost Claude Code computed per request and the skill each request is attributed to. A session that is in the local data and in an export is counted once.
