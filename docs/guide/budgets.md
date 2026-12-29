# Budgets

A budget says what a day, a week or a month may cost. The Cost view of the [desktop application](#in-the-application) and `agentlens budget` show how much of each is used, `agentlens budget --check` tells a script by its exit status, and the MCP tool `budget` lets an agent ask how much is left.

The cost is a **list price**: tokens times the price table, or what a client reports. It is not the bill of a subscription, which does not change with your use.

## The file

Budgets are in `~/.config/agentlens/budgets.json` (`$XDG_CONFIG_HOME/agentlens/budgets.json` if that variable is set). You write it; AgentLens only reads it.

```json
{
  "budgets": [
    { "amount_usd": 100, "per": "month" },
    { "name": "webshop", "amount_usd": 10, "per": "day", "project": "/home/me/work/webshop", "warn_at_percent": 70 },
    { "amount_usd": 25, "per": "week", "source": "claude-code" }
  ]
}
```

| Field             | Meaning                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------ |
| `amount_usd`      | required, above 0                                                                          |
| `per`             | required: `day`, `week` or `month`                                                         |
| `name`            | default: the window, the source and the project, for example `week claude-code`            |
| `source`          | only this [source](sources.md): `claude-code`, `opencode`, `copilot-cli`, `vscode-copilot` |
| `project`         | only the sessions that ran in this directory (an absolute path) or below it                |
| `warn_at_percent` | above 0, at most 100; default 80                                                           |

A field that is not in this table, or a wrong value, is an error that names the file: a misspelled `project` would otherwise widen the budget to everything.

## The windows

A window is the current calendar day, week (from Monday) or month in the [time zone](getting-started.md#time-zone) of the system, or of `--tz`. It starts anew with the next one; nothing is carried over.

## What counts

- The requests made in the window, also those of a session that started before it. For the same window, source and project the cost is the total of [`agentlens cost`](analyses.md#cost).
- Measured and estimated cost together, shown apart; `~` marks an estimate.
- A request without a price is **not** in the cost. The line below the table names them with their models; add a price in [`prices.json`](analyses.md#cost).
- Premium requests and AI credits (GitHub Copilot) are units of their own and not part of the cost.

`--since`, `--until`, `--source`, `--project` and `--session` are ignored, and each one given is named on stderr: the budgets define the window and the selection. `--otel` applies.

## The output

```sh
agentlens budget
agentlens budget --format json   # or csv; --envelope works as for the other commands
```

The table has one row per budget: name, window, amount, cost so far, the share used, the cost projected to the end of the window and the state.

| State      | Meaning                                                                |
| ---------- | ---------------------------------------------------------------------- |
| `ok`       | below `warn_at_percent`                                                |
| `warning`  | at or above `warn_at_percent`, below the amount                        |
| `exceeded` | at or above the amount                                                 |
| `unknown`  | the window has requests and none has a price: the cost is not known    |

The projected cost is always an estimate (`~`), and `n/a` while less than 5 % of the window has passed or the cost is unknown.

## In the application

The [Cost view](application.md#budgets) of the desktop application shows every budget above the cost table. A budget is set in the file only: the application does not edit it.

## Exit statuses

Without `--check` the status does not depend on the budgets. With it:

| Status | Meaning                                                |
| ------ | ------------------------------------------------------ |
| `0`    | no budget is exceeded or in `warning`                  |
| `1`    | an error, for example a broken `budgets.json` or price file |
| `2`    | a wrong argument                                       |
| `3`    | a budget is exceeded                                   |
| `4`    | none is exceeded and at least one is in `warning`      |

`--check` prints the same output. A budget in state `unknown` and one with unpriced requests are named on stderr and do not change the status: `0` then does not say that the budget holds. Without a budget, `--check` prints no table and no line, and the status is `0`.

## In a script

```sh
#!/bin/sh
# Start an unattended run only while the budgets allow it.
status=0
agentlens budget --check >&2 || status=$?
case $status in
  0) ;;
  4) echo "a budget is almost used up" >&2 ;;
  3) echo "a budget is exceeded, not starting" >&2; exit 1 ;;
  *) echo "cannot check the budgets" >&2; exit 1 ;;
esac
# start the agent here
```

## As a Claude Code hook

A [hook](https://docs.claude.com/en/docs/claude-code/hooks) that ends with status 2 blocks what it was called for. This one in `~/.claude/settings.json` blocks a new prompt while a budget is exceeded, and shows you the table:

```json
{
  "hooks": {
    "UserPromptSubmit": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "agentlens budget --check >&2; if [ $? -eq 3 ]; then exit 2; fi"
          }
        ]
      }
    ]
  }
}
```

It lets the prompt through when the check fails for another reason, such as a broken file. Each prompt reads the sessions of the current windows, so it takes a moment.

## For an agent

The [MCP server](mcp-server.md) has the read-only tool `budget`, with the optional parameter `tz`. Its `data` is the report of `agentlens budget --format json`.
