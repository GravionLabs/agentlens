# Getting started

## Install

[Download](download.md) the command line (and the MCP server) or the desktop application for your platform, unpack the archive and put `agentlens` on your `PATH`.

## First commands

```sh
agentlens scan                       # which sources exist, how many sessions
agentlens skills --since 30d         # skill usage and token cost
agentlens unused --days 30           # installed skills, agents and MCP servers nobody used
agentlens cost --since 30d           # cost per model, measured vs. computed
agentlens resources --since 30d      # peak memory and CPU time, from poimen
agentlens report --html report.html  # one self-contained page that works offline
```

`scan` comes first: it tells you which of the four [sources](sources.md) AgentLens found and how many sessions it read. Everything else works on those sessions.

## Narrowing down

Every command takes the same filters ([`budget`](budgets.md) only `--tz` and `--otel`: the budgets define the window and the selection; [`status`](live.md) is about one session of now):

| Flag                | Meaning                                                                                                            |
| ------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `--since <WHEN>`    | Start of the period: a duration (`12h`, `30d`, `4w`) or a date (`2026-10-01`); what it selects is said below.      |
| `--until <WHEN>`    | End of the period, excluded, same forms as `--since`; with `--since` the period is closed.                         |
| `--tz <NAME>`       | Time zone of dates and days, as an IANA name (`Europe/Zurich`); default: the zone of the system.                  |
| `--source <ID>`     | Only this source (repeatable): `claude-code`, `opencode`, `copilot-cli`, `vscode-copilot`.                         |
| `--project <DIR>`   | Only sessions that ran in this project directory or below it, including its git worktrees (see below).             |
| `--session <ID>`    | Only the session with this id (repeatable), for example Claude Code's `session_id`; its subagents count, an unknown id gives an empty result. |
| `--role <ROLE>`     | Only `cost`, `efficiency`, `flow` and `compare`: sessions that started at least one run of this role (repeatable, any of them matches); see below. |
| `--format <FORMAT>` | `table` (default), `json` or `csv`; see [Reports and export](reports-and-export.md).                               |
| `--otel <FILE>`     | Add an [OpenTelemetry export](../telemetry.md) to the analysis (repeatable).                                       |
| `--rounded`         | Token counts in text tables as `1.55 M`, `2.11 k` or `3.20 B` instead of the full number; JSON and CSV stay exact. |

A period is `[since, until)`. The analyses and the session list count what happened in it (requests, events and samples), also of a session that started earlier or goes on afterwards, so the cost of adjacent periods adds up ([what each analysis does](analyses.md#cost)); what happened before it is context only (a skill that was loaded earlier and is still in the context). `trend` and `tips --changed-at` compare two such periods, so a session can count in both, each time with its own requests. Only the figures of a whole session (duration, peak context, commits, pull requests) belong to the period in which it ends. A duration counts back from now, a date is midnight in the [time zone](#time-zone), and an RFC 3339 instant is taken as given. `--until` must be later than `--since`. For example, `agentlens cost --since 2026-10-01 --until 2026-11-01` is the cost of October.

### Time zone

Dates and days are those of the time zone of the system AgentLens runs on. `--tz <NAME>` (for the [MCP tools](mcp-server.md): `tz`) chooses another one by its IANA name; an unknown name is an error. If the zone of the system cannot be read, UTC is used and a warning says so.

- A date (`--since 2026-10-01`, the same for `--until`, `--against` and `--changed-at`) is midnight in the zone, or the first instant of that day where summer time skips midnight. An instant (`2026-10-01T00:00:00Z`, or with another offset) stays that instant.
- A day (the uses per day of the skills) is a calendar day of the zone, so it can have 23 or 25 hours.
- `7d` and `4w` count back from now to the same clock time, also across a change to or from summer time; `12h` is twelve elapsed hours.
- JSON and CSV keep their instants in UTC. A time or day shown without an offset (the session table of `cost`, the windows of `trend`, the HTML report) is in the zone.

A script that needs the same result on every machine passes `--tz UTC` or instants.

### Roles

`--role <ROLE>` narrows `cost`, `efficiency`, `flow` and `compare` to the sessions that started at least one run of that role, with all their requests in the period (not only those of the role). A role is a key of the `roles` table of `agentlens efficiency --section roles`: the name of a forked skill, else the workflow phase, else the agent type of the run. Several `--role` flags match any of them. A session without subagent runs never matches, and neither does the main agent. For example, `agentlens cost --by session --role Explore` is the cost of the sessions that used an `Explore` subagent.

### Git worktrees

A session that ran in a git worktree (for example `<repo>/.worktrees/<name>`) belongs to the main repository: AgentLens reads the worktree's `.git` file and its `commondir`, read-only, and uses the repository as the project. `--project <repo>` therefore finds the sessions of its worktrees, and `cost --by project` has one row per repository. If the worktree is already removed, the path is cut at its `.worktrees` segment; any other path stays as it is.

## Reading the numbers

A leading `~` marks an estimate; a value without it was reported by the client; `n/a` means the client does not record it. [Measured and estimated](measured-and-estimated.md) explains the rule, and the [analyses](analyses.md) explain the columns.
