# 0014: What a period selects, and in which time zone

- Status: Accepted (owner decisions of 2026-12-28)
- Context: PBI #778, Feature #737; implementation in #779 to #784
- See also: [ADR 0012](0012-resource-data-source.md) (resource samples), [output_contract.rs](../../crates/agentlens-core/tests/it/output_contract.rs) (the schema version)

## Context

Until now a session counts as a whole in the period in which it ends (`SessionFilter::matches`). A session that started three weeks ago and was resumed today puts its whole cost into `--since 1d`, and one that is resumed after `until` disappears from a closed period. A date is midnight UTC and a day is a UTC day, so for most users "today" starts at the wrong hour.

## Options

1. **A period selects requests, in local time.** Every request counts in the period in which it was made; dates and days are those of the user's zone. **Chosen.**
2. **A period selects requests, in UTC.** Not chosen: the cost would be right, but a date and a day would still not be the user's. A user in UTC+2 would find the first two hours of a day in the day before.
3. **A period selects sessions, in local time.** Not chosen: a day would be the user's, but a long or resumed session would still put all its cost into one period, so the cost of a period would not be the cost of what was done in it.

## Decision

### Taken by the owner on 2026-12-28

- **Option 1 of #737.** A period selects requests, in local time by default; `--tz` and a setting of the application override the zone. Session-level figures stay with the period in which the session ends.
- **A session that does not end in the period** shows the cost of its requests in the period. Its duration, peak context, commits and pull requests are `n/a` in tables and CSV. The JSON keeps the values of the whole session and gets a new field that says whether the session ended in the period (an added field, compatible).
- **The schema version stays 2**, because no field is renamed, removed or retyped. The compatibility page and the changelog name the change of meaning.

Everything below that goes beyond these three is **derived** from them, and marked so.

### The rule

A period is `[since, until)`: an instant equal to `since` is in it, one equal to `until` is in the next. A missing bound is open.

- **Counted** is an event whose timestamp lies in the period.
- **Before `since`** events stay readable as context, but are not counted. A skill loaded before the bound is still carried by a request inside it: the period has the carry, not the use.
- **At or after `until`** nothing is read: such an event is neither counted nor context. What a figure would only learn there stays unknown.
- **An event without a timestamp** is counted if its session ends in the period.
- **The end of a session** is its recorded end, or its start if it has no end. It "ends in the period" if that instant lies in `[since, until)`. The end of a session that still runs is the last one recorded so far.
- **A session without any time** (no end and no start) passes every period, as today, and counts as ending in it. Its events without a timestamp are counted. It is the one case in which adjacent periods count something twice.

Derived, about the session as a whole:

- **The session record is not cut.** Three things come from the whole session, also from after `until`, and are the only exception to the rule above: its start and end; what it is selected and grouped by (project, branch, model, issue, the roles of `--role`); and the whole-session values the JSON keeps. Without this, the groups of adjacent periods would not add up. An OpenTelemetry export is merged into the whole session before the period applies.
- **A session belongs to the selection** if it has a counted event or ends in the period. The second part matters where the recorded end is later than the last event (the transcripts of Claude Code and Copilot CLI hold records with a time that are no event): such a session can have no request in the period, but its session-level figures belong there.

### Every figure at a bound

"Own time" means the timestamp of the unit decides. The last column says who decided: *owner* for the decisions above, *derived* for what follows from them.

| Figure | Unit | Treatment at a bound | Basis |
| --- | --- | --- | --- |
| **Cost, tokens, requests** | | | |
| Cost, input, output and cache tokens, requests, unpriced requests, premium requests, AI credits; also by model, project, branch, issue, session, `--what-if` | request | Own time. Adjacent periods add up to the whole. | owner |
| Cache hit rate, subagent share, large-context requests, average context | request | Computed from the counted requests. | derived |
| `--without` | request | Takes from each counted request the baseline, load and carry tokens this table counts in the period. | derived |
| Agent runs (roles table, call graph), figures per run | run (made of requests) | A run counts if it has a counted request; a run without any request counts at its start. Its requests count by their own time, so a run can count in two periods. The main agent is one run per session with a counted request. | derived |
| **Skills** | | | |
| Skill uses (loads, file uses, uses per day, first and last use), ignored commands | event | Own time. File uses do not count if the session edited the skill before `until`, also before `since`. | derived |
| Baseline | request | Listing tokens times the counted requests. | derived |
| Load | event | Counts once, with its use. Its size is the measured growth if the next request lies before `until`, else the estimate, as for a load that no request followed. | derived |
| Carry | request | Every counted request that carries the content, also of a skill loaded before `since`; a compaction before `since` has ended it. The first request after a load is part of the load, as today, so it is no carry. | derived |
| Follow-on tokens, calls and errors, and the calls and errors outside the follow-on windows | request, event | Own time; the load that opened the window may lie before `since`. | derived |
| Repeat loads, misfires, compactions soon after a load | event (the load) | Count with their load. Loads before `since` are known. A follow-on window still open at `until` gives no signal. | derived |
| Unused skills, agents, MCP servers | event | Unused means no counted use. A skill that a counted request still carries is not called unused, although its uses in the period are 0. For this the first request after a load counts as well, although its tokens belong to the load. | derived |
| **Static context** | | | |
| Static context items | request | An item is carried by the counted requests after its announcement, also when that lies before `since`. Item count and size count once per session, if a counted request carries the item or the item was announced in the period. | derived |
| First-request context (per session, per run) | request | Counts in the period in which the real first request was made. A later request never takes its place, also when the first one lies before `since`. | derived |
| **Session-level figures** | | | |
| Peak context, duration | session | The whole session, in the period in which it ends; otherwise `n/a` in tables and CSV, whole-session value in JSON. | owner |
| Total and mean session time (`compare`) | session | Over the sessions that end in the period. | derived |
| First and last context, near the limit, files written and read | session | As peak context. | derived |
| Commits, pull requests | session | As peak context. A row that groups sessions adds up those of the sessions that end in the period. | owner; the sum derived |
| Cost per commit and per pull request | session | The whole cost of the sessions that end in the period, divided by their results. It is therefore not the cost column of the row divided by its results. `n/a` like the results. | derived |
| **Session counts and medians** | | | |
| Session count | session | The sessions with a counted event, so a session can count in two periods. A window of the trend counts the sessions with a counted request. Without a bound no session count changes. | derived |
| Session count of one figure (sessions that loaded a skill, that had a retry loop) | session | The sessions in which the figure has something counted. | derived |
| Session list | session | Every session of the selection that has a request at all. Its request count is that of the period (it can be 0). | derived |
| Median of requests per session | session | Over the sessions that end in the period, each with all its requests, because it is compared with whole sessions. | derived |
| Timeline and call tree of one session | session | Always the complete session; a period never cuts them. | derived |
| **Events** | | | |
| Compactions, tool calls, tool errors, hook runs, permission prompts | event | Own time. | derived |
| Retry loops | event | Count at the call that completes the loop (the third), so each counts exactly once and nothing after `until` is needed. The calls before `since` are known; the calls and errors of the loop are those before `until`. | derived |
| **Resources** | | | |
| Resource samples: peak memory, CPU time, number of samples | event (the sample) | Own time; a sample is not split. The peak is that of the counted samples and never `n/a` because of the session's end. A sample is tied to its session among all sessions, and a counted sample is enough for the session to be in the report. | derived |
| **Advice, tips, trend** | | | |
| Saving and tokens of a finding, period cost, share of the period | request | Only counted requests, so no share is above the cost of the period, which equals the total of `cost`. | derived |
| Findings that compare a request with an earlier one (context size, cache expiry) | request | The request counts by its own time; the first or previous request of the session is the real one, also before `since`. | derived |
| Retry loops as a finding | event, request | Lists the loops counted in the period; the saving is that of their counted requests. | derived |
| Findings about a whole session (no outcome, stuck session, context hygiene) | session | Judge the sessions that end in the period, by all their events. | derived |
| Trend and the check of a tip | as each figure | Each window is a period of its own: a session that crosses the border counts in both, each time with the requests of that window. | derived |
| Events per source (`sources`) | event | Own time. | derived |
| Warnings and read errors | session | Those of every session read; they have no time. | derived |

A figure added later takes the unit it is made of: a sum over requests or events goes by their own time, a value that only a whole session has goes by the end of the session.

### Time zone

- **Default:** the time zone of the system AgentLens runs on. If it cannot be read, UTC is used and a warning says so (derived, #783).
- **Override:** `--tz` with an IANA name (`--tz Europe/Zurich`) on the command line, the parameter `tz` of the MCP tools, and the setting "Time zone" of the application, which applies to the application only. An unknown name in `--tz` or `tz` is an error; a stored setting the system does not know falls back to the system's zone (derived, #783 and #784).
- **A date** without a time (`2026-10-01`) is midnight in that zone, for `--since`, `--until` and `--against` alike. Where a change to summer time skips midnight, it is the first instant of that date (derived).
- **An RFC 3339 instant** (`2026-10-01T00:00:00Z`, or with another offset) stays that instant, whatever the zone.
- **A day** (`uses_by_day`, a cost per day) is a calendar day of that zone, so it can have 23 or 25 hours (derived).
- **Durations** count back from now. `7d` and `4w` land on the same clock time in that zone, `12h` is twelve elapsed hours (derived).
- **The trend** keeps comparing with the window of the same elapsed length right before, and "per day" stays per 24 hours (derived).
- **Output:** the model and the instants in JSON and CSV stay UTC. A time or day shown to a person without an offset is in the chosen zone (derived).

## Consequences

- The figures of a period with a bound change; without `--since` and `--until` only the figures per day do. A date in an existing script means another instant, by the offset of the zone; a script that needs UTC passes an instant or `--tz UTC`.
- The cost of adjacent periods adds up to the cost of the whole. Session counts, run counts and rates do not, and the guide has to say so.
- The figures in one row can have different units: a session that ends in the period but started before it shows the cost of its requests in the period next to its whole duration and all its commits.
- An analysis has to walk the whole session up to `until` for its context and may only add what counts; reading a clipped copy of the session would lose the skills, items and first requests before `since`.
- The same command can give another result on a machine in another zone. Tests set the zone explicitly.
- No figure needs a new decision in #779 to #784. A case this table does not cover is added here, not decided in the code alone.
