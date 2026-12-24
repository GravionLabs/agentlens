# 0012: The source of resource data

- Status: Proposed (the source was decided by the owner on 2026-12-03 and confirmed on 2026-12-21; the record waits for acceptance)
- Context: PBI #608, Feature #595; the file in GravionLabs/poimen#2398; the following PBIs #609 to #612
- See also: [ADR 0004](0004-mcp-server.md) and [ADR 0006](0006-cli-tools-links.md) (the two opt-in exceptions to "AgentLens only reads files")

## Context

Feature #595 asks what a session, project, branch or issue used in memory and CPU, and which commands cause the peaks. No file a client writes holds these values: the Copilot CLI session store has no such column (checked on 2026-12-03), and no adapter reads one from Claude Code, OpenCode or VS Code Copilot data. The values therefore have to come from a sampler. AgentLens reads files and has no background process.

poimen, the terminal workspace of GravionLabs, already samples memory and CPU per terminal (GravionLabs/poimen#1480) and, since GravionLabs/poimen#2398, appends every sample to a file. Its format is documented in [the protocol of poimen-server, "Resource samples file"](https://github.com/GravionLabs/poimen/blob/main/docs/protocol.md#resource-samples-file).

## Options

1. **From poimen.** poimen samples and writes a documented local file, AgentLens reads it.
   - AgentLens keeps "AgentLens only reads files" and needs no new exception.
   - The machine is measured once, by the program that owns the terminals and knows which process tree belongs to which agent session.
   - Only sessions that ran in a poimen terminal have data. AgentLens depends on a file format of another repository.
2. **An own sampler in AgentLens.**
   - Works without poimen.
   - Needs a background process that runs while the agents run, a way to install and stop it, a further exception to the read-only rule for the file it writes, and its own code per platform to find the process tree of an agent.
   - With poimen running, the machine is sampled twice.

## Decision

**Option 1**, decided by the owner on 2026-12-03 and confirmed on 2026-12-21. Option 2 is rejected. This supersedes the decision of GravionLabs/poimen#1480 that poimen writes no samples file.

## What AgentLens needs from the file

This is the contract for GravionLabs/poimen#2398, compared with the documented format, version 1.

**Location, found through `Env`** (never from the real home directory):

| Platform | State directory                                                                                                        |
| -------- | ---------------------------------------------------------------------------------------------------------------------- |
| Unix     | `$POIMEN_STATE_DIR`, else `$XDG_STATE_HOME/poimen`, else `~/.local/state/poimen`                                       |
| Windows  | `$POIMEN_STATE_DIR`, else `%LOCALAPPDATA%\poimen-server`, else `~\AppData\Local\poimen-server`                         |

The files are `resources.1.jsonl` (older) and `resources.jsonl` in that directory. The rc channel of poimen uses `poimen-rc` and `poimen-server-rc` instead of `poimen` and `poimen-server`; AgentLens reads both channels. `POIMEN_STATE_DIR` and `XDG_STATE_HOME` become known variables of `Env`.

**Record per sample** (JSON Lines, one object per terminal and sample):

| Need                   | Field                                      | Note                                                                             |
| ---------------------- | ------------------------------------------ | -------------------------------------------------------------------------------- |
| Format version         | `v` (1)                                    | A line with an unknown `v` is skipped with a warning; unknown fields are ignored |
| Time                   | `at_ms`                                    | Unix milliseconds, read as `jiff::Timestamp`                                     |
| Terminal and space     | `terminal_id`, `space_id`                  |                                                                                  |
| Tie to a session       | `agent`, `session_id`, `cwd`               | `agent` and `session_id` are absent without an agent or while it has none        |
| Memory and its kind    | `memory_bytes`, `memory_kind`              | The terminal's process tree; `pss` or `rss`                                      |
| CPU                    | `cpu_percent`                              | Percent of one core. The file has no CPU time (open point 1)                     |
| Process or command     | `processes`                                | The three largest by memory; `command` is the process name, not the command line  |

**Retention** is poimen's: by size, 8 MiB per file and one old file, so at most 16 MiB and no age limit. AgentLens keeps no copy, so a session whose samples were rotated away has no data.

A malformed line produces a warning and is skipped. A last line without a newline is partial and is skipped without a warning. A rotation between the reads of the two files must not count a line twice.

## How a sample is tied to a session, project, branch and issue

1. **By session id.** A line with a `session_id` belongs to the session with that id of the client that `agent` names. It is never assigned to another session, also when AgentLens does not find that one.
2. **Else by working directory and time range.** A line without a `session_id` belongs to the session whose working directory (the worktree, if it ran in one, else the project directory) equals `cwd` and whose start and end enclose `at_ms`. A line whose `agent` names another client is excluded. If no session or more than one fits, or the session has no start or end, the line stays unassigned.
3. **Project, branch and issue come from the session**, as in `agentlens cost`: its project directory (a worktree counts for its repository), the branch it records, and the issue from the branch, else from the first commit. The file holds none of these three, and AgentLens does not guess them from `cwd` for an unassigned line.

Over a group, the peak memory is the highest peak of its sessions (peaks of sessions that ran at the same time are not added) and carries the memory kind of its sample; CPU time is the sum.

## Missing data, measured and estimated

- **No data is shown as none, never as zero:** `n/a` in the command line and the application, an absent or null value in JSON. This holds for a session that did not run in poimen, ran on Windows (poimen reports no samples there), lost its samples to the retention, or cannot be tied to them. A group says how many of its sessions have data.
- **Gaps are not zero either.** poimen samples only while a terminal has a child process, so a time without a line is unknown.
- **Measured** (sampled by poimen): `memory_bytes` and `cpu_percent` of a line tied by session id, and the peaks taken from them. A measured peak is the highest sample; a shorter spike between two samples (10 s apart) is not in it.
- **Estimated** (computed by AgentLens, shown with a tilde): CPU time, as the sum of `cpu_percent` / 100 times the 10 s interval; and every value that includes a line tied by working directory and time range, because that tie is a heuristic.

## Open points for GravionLabs/poimen#2398

The format is delivered; these are needs it does not meet or does not say. Each would be an added field or a sentence in the documentation, so `v` stays 1.

1. **CPU time.** A cumulative CPU time per sample. `cpu_percent` is the CPU time the processes used since an earlier reading of the process table, divided by the time between the two (since GravionLabs/poimen#2196). A CPU time derived from it is rough: that reading can be newer than 10 s (`terminal.list` or `terminal.processes` read the table in between, or the sampler had no recent reading and read twice, 500 ms apart), the CPU time of a process that ended between two readings is lost, and the interval is assumed (open point 2).
2. **The sample interval** (`interval_ms`) in the line. Until then AgentLens takes the documented 10 s.
3. **The command.** `processes` holds process names of the three largest by memory only: a command that uses much CPU and little memory can be missing, and two builds cannot be told apart.
4. **The values of `agent`** and whether `session_id` is, for each of them, the id the client writes in its own files.
5. **What `cwd` is:** the directory the terminal started in or the current one of the agent. The tie without a session id depends on it.
6. **The documentation of `cpu_percent`.** The `terminal.processes` row of poimen's protocol still describes the value of `ps` (a lifetime average on Linux, a decayed recent load on macOS), which GravionLabs/poimen#2196 replaced.

## Consequences

- AgentLens gets one read-only adapter for the samples file (#609). It emits normalized events; the analysis (#610) does not read the file itself.
- No sampler and no background process in AgentLens, and no further exception to the read-only rule.
- Every number is marked as measured (sampled by poimen) or estimated, as for tokens.
- Sessions that did not run in poimen are shown as having no data.
- If AgentLens runs without the `POIMEN_STATE_DIR` that the poimen server has (for example an application started from the desktop), it does not find the file and shows no data.
- A breaking change of the format raises `v`; until AgentLens knows it, those lines are skipped with a warning.
- The file holds working directories and session ids. AgentLens sends it nowhere; its reports hold the process names, and no command lines.
