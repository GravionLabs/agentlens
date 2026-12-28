# The Raycast extension

The AgentLens extension for [Raycast](https://www.raycast.com) shows what your coding agents cost, inside the launcher: today's cost in the menu bar, the sessions by cost and the skills that were used and the ones nobody used. It does not analyse anything itself. It runs the `agentlens` command line tool and shows its report, so the numbers are the same as on the command line.

## Platforms

Raycast runs on **macOS and Windows**. The extension is written for those two.

Vicinae on Linux runs Raycast extensions, but this extension is **not verified there yet**: the menu bar command may not work. Use the command line or the desktop application on Linux.

## Install

The extension is **not in the Raycast Store**. Local import from a clone of this repository is the only install for now.

1. Install AgentLens first ([Download](download.md)).
2. Clone the repository and build the extension:

   ```sh
   cd raycast
   npm ci
   npm run dev
   ```

3. In Raycast, run **Import Extension** and choose the `raycast` folder of the clone.

`raycast/` in the repository is the source of truth for the extension. A new release of AgentLens does not update the extension: pull the repository and run `npm ci && npm run dev` again.

## Preference: the path of agentlens

The extension looks for `agentlens` in this order:

1. The **AgentLens Path** preference, when it is set. It must name a program; a path that is not one is an error, because another binary could show other numbers.
2. The `PATH` of the program.
3. The places the installers use: `~/.local/bin/agentlens` on macOS and Linux (and `/usr/bin/agentlens` on Linux), and `%LOCALAPPDATA%\AgentLens\agentlens.exe` on Windows.

A graphical program on macOS does not get the `PATH` of your shell, so when the command line tool is not found, set the preference to its full path. The `~` at the start of the path is expanded. The installers and their options are on the [Download](download.md) page.

## The commands

| Command | What it shows | Periods and filters |
| --- | --- | --- |
| **AgentLens Cost** (menu bar) | Today's cost in the menu bar. Its menu shows today, the last 7 days and the last 30 days, with the cost per source and the premium requests under today. It refreshes every 10 minutes. | Today starts at local midnight. The 7 and 30 days are rolling. No filters. |
| **Sessions by Cost** | The sessions of your coding agents, the most expensive first, with a detail pane and actions. | Period: Today, Last 7 days, Last 30 days. Source: all sources or one of them. |
| **Skill Usage** | The skills that were used, and the installed skills, agents and MCP servers that nobody used in the period. | Period: Last 7 days (the default) or Last 30 days. Source and project. |

The costs and token counts follow the rules of the [measured and estimated](measured-and-estimated.md) page: a tilde (`~`) marks an estimate, and `n/a` means the client does not record the value. It is never shown as zero. The figures are the ones the [analyses](analyses.md) of the command line print.

## Privacy

To read your data, the extension only runs the `agentlens` program and reads its output. Sessions by Cost also checks that the project folders of the report exist and asks the local `git` program for the URL of the `origin` remote of each project, to offer the link to its issue. This contacts no server. The extension does not write to your client data: AgentLens reads the session files as described on the [Privacy](privacy.md) page. Raycast keeps the last report of each command in its cache so that a view opens at once; that cache stays on your machine.

## Troubleshooting

**"AgentLens not found".** The `agentlens` program is not on the `PATH` of Raycast and not in an installer location. Set **AgentLens Path** in the extension preferences to its full path (open the preferences from the error view). On macOS, run `which agentlens` in a terminal to find it.

**"Please update the extension" or "Please update AgentLens".** The extension reads one version of the report layout (`schema_version` 2). When AgentLens prints another version, the message says which side to update: a newer AgentLens needs a newer extension, and an older AgentLens, or one without the envelope flag `--envelope`, needs to be updated to a release that prints the version. Install the latest release of AgentLens; the extension does not read a report it does not know.

**"AgentLens took too long".** A report of many sessions can take a while. The extension stops after 60 seconds and keeps the last value of the menu bar, marked as stale.

Copy the error with its action *Copy Error* when you report a problem: it has the message and what `agentlens` wrote to its error output.
