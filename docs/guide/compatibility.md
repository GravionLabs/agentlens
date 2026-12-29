# Compatibility

What AgentLens prints is meant to be read by other programs: the JSON and CSV of the command line, the results of the [MCP server](mcp-server.md), the files of the [export](reports-and-export.md). This page says what you can rely on and what may change.

AgentLens is **before 1.0**: the rules below hold, but a breaking change is allowed. It is then announced in the changelog and raises the schema version, never silent. From 1.0 on, a breaking change needs a new major version.

## What is stable

| What                               | The promise                                                                                                                                                                                         |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Commands and flags**             | The names of the commands (`scan`, `skills`, `advise`, `context`, `unused`, `tips`, `flow`, `cost`, `efficiency`, `compare`, `trend`, `resources`, `budget`, `status`, `report`, `import-otel`, `mcp-setup`) and of their flags keep their meaning.                      |
| **Exit statuses**                  | `0` success, `1` an error, `2` a wrong argument; `agentlens budget --check` also ends with `3` when a budget is exceeded and with `4` when none is and one is in `warning`. |
| **JSON of the analyses**           | Field names and types of the reports (`--format json`, the `data` of an MCP result, the JSON export). A field is not renamed, removed or retyped without raising the schema version.                 |
| **The `schema_version`**           | The envelope of the MCP results and of the application's commands says which layout of `data` it has. A new field does **not** raise it, a renamed, removed or retyped one does.                     |
| **CSV**                            | The columns that exist keep their name and their position. A new column is appended at the end of the table.                                                                                        |
| **MCP**                            | The names and parameters of the tools (`sources`, `skills`, `advice`, `tips`, `context`, `unused`, `flow`, `cost`, `resources`, `budget`, `efficiency`, `compare`, `trend`, `sessions`, `timeline`, `call_tree`, `status`), the names and arguments of the prompts (`optimize-skills`, `tips`) and the address `agentlens://glossary` of the resource.  |
| **Measured or estimated**          | A count that can be an estimate carries a `measured` flag, or sits in a field that is measured by definition (the usage a client reports). The [rule](measured-and-estimated.md) does not change.     |

The layout is guarded by snapshots of the JSON of every analysis (`crates/agentlens-core/tests/it/output_contract.rs`): a change of shape fails the tests until someone decides what kind of change it is.

**Changed before 1.0:** a date without a time (`--since 2026-10-01`) and a day (`uses_by_day`) were UTC; they are now those of the [time zone](getting-started.md#time-zone) of the system. No field changed, so the schema version stays. Pass `--tz UTC` (MCP: `tz`) for the old meaning.

## What a consumer has to expect

- **New fields appear.** Ignore the fields you do not know. A field that is added is a compatible change (for example `file_uses` and the `schema_version` itself).
- **Values of an enumeration can grow:** the `kind` of a finding of `advise`, the kind of a context item, a source id. Handle an unknown one gracefully.
- **A missing value is `null` or `n/a`, not 0.** A client that does not record something has no number for it.

### Changes of meaning

A figure can change its meaning while its field stays the same, which does not raise the schema version. Such a change is named here and in the changelog.

| Release | What changed |
| ------- | ------------ |
| next    | `cost` with `--since` or `--until` counts the requests made in the period. Before, it counted all requests of the sessions that ended in it. Commits, pull requests and the cost per result are still those of the sessions that end in the period, with their whole cost, so `usd_per_commit` is no longer always the cost of the row divided by its commits. The new field `ended_in_period` of a session (`--by session`) says whether its session-level figures belong to the period. Without a period nothing changes. |
| next    | `skills`, `report`, `advise`, `tips`, `context` and `unused` with `--since` or `--until` count what happened in the period. Before, they counted all of the sessions that ended in it. A skill loaded before the period and still in the context has the carry of the requests in it and 0 `invocations`; `unused` does not list it, and the new field `carried` of an item (JSON and CSV) says so. The findings about a whole session judge the sessions that end in the period. `period_cost_usd` of the tips is the total of `cost` for the same filters. Without a period nothing changes. |
| next    | `scan`, `efficiency`, `flow`, `compare`, `resources` and the session list (CLI, MCP, application) with `--since` or `--until` count the requests, events and samples of the period, as `cost` does. Before, they took the sessions that ended in it as a whole. Added: `ended_in_period` on the rows of `flow` growth (also a last CSV column) and on the sessions. Context sizes, near limit and files of a session that does not end in the period are `n/a` in tables and empty in CSV. |
| next    | `trend` and `tips --changed-at` (MCP: `tips` with `changed_at`) count in each window the requests and events made in it. Before, a session counted as a whole in the window in which it ended. A session that runs across the border of the windows now counts in both, so the requests, tokens and cost of adjacent windows add up and the session counts do not. `sessions` of a window is the number of sessions with a request in it. A skill loaded before a window and still carried in it is listed with its carry and 0 loads, and its `status` counts it as present. No field changed. |

## What is not promised

- The text of the tables of the command line, their column widths and the order of their rows.
- The wording of explanations, notes and actions (`explanation`, `action`, `notes` of the findings of `advise`, the descriptions of the MCP tools). The structure around them is stable, the sentences are not.
- The **estimates** themselves: how a size is estimated (characters divided by four today, [exact counts](exact-tokens.md) when asked) may be improved, and an estimate is marked as one.
- The layout and the script of the HTML report; its data is the skill report with its own schema version.
- The files of the agents that AgentLens reads. The clients change their formats without notice; AgentLens skips what it does not understand and says so in a warning.

## The schema version

| Schema version | Releases            | What changed                                                                                                                                                                  |
| -------------- | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1              | up to 0.7           | The first layout.                                                                                                                                                             |
| 2              | 0.8 and later       | The tokens of context rows, the idle cost of unused items, the carry of a skill and the skill overhead of `compare` became `{ count, measured }` instead of a bare number. |

The version is in the envelope `schema_version` of the MCP results and of the application's commands, and in the `meta` of the HTML report. The JSON of the command line is the report itself, without an envelope, unless `--envelope` is given: it then has the schema version of the release that printed it, which this table gives.

With `--envelope`, every command that prints JSON wraps the report, so a program that reads it can tell which layout it got:

```sh
agentlens cost --format json --envelope
```

```text
{
  "schema_version": 2,
  "data": …the report, as printed without the flag…
}
```

`data` is the same text as the output without the flag. Warnings stay on stderr; the envelope has no `warnings` and `errors` of the MCP results. The flag needs `--format json`. A release without it rejects `--envelope` as an unknown argument: update AgentLens.
