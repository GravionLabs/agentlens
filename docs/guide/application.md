# The desktop application

The application shows the same analyses as the CLI with shared filters, and the same numbers with the same marking (`~` estimated, `n/a` not recorded). It reads the same client files and never writes to them. [Installers](download.md) are attached to every release.

## Views

The sidebar lists the views in three groups, Data, Optimize and Analyze, followed by the Glossary and the [settings](#settings):

| View       | Shows                                                                         |
| ---------- | ----------------------------------------------------------------------------- |
| Sources    | which agents were found, where, and how many sessions and events were read    |
| Live       | the sessions with activity in the last minutes, updated while the view is open |
| Timeline   | the context size of every request of one session                              |
| Flow       | context growth, tool errors and retry loops, hooks, waits and agent calls     |
| Skills     | uses and cost per skill, with a cost split chart                              |
| Unused     | installed skills, agents and MCP servers nobody used, and their idle cost     |
| Context    | what the clients add to every request, by owner or by project                 |
| Advice     | what to change to save tokens, with the numbers behind each suggestion        |
| Cost       | budgets, and cost per model, project, branch, issue, session or day           |
| Efficiency | cache hit rate and the share of subagents                                     |
| Compare    | the agents side by side                                                       |
| Resources  | peak memory and CPU time, and the commands with the highest use               |
| Glossary   | the terms (overhead, baseline, carry, …) in one place                         |

The [analyses](analyses.md) page explains what each one means.

![Sources: the top tip and one card per coding agent](../../site/public/screenshots/overview-light.png#gh-light-mode-only)
![Sources: the top tip and one card per coding agent](../../site/public/screenshots/overview-dark.png#gh-dark-mode-only)

![Skills: usage figures, the cost split chart and the skill table](../../site/public/screenshots/skills-light.png#gh-light-mode-only)
![Skills: usage figures, the cost split chart and the skill table](../../site/public/screenshots/skills-dark.png#gh-dark-mode-only)

![Context: what the clients add to every request, by owner](../../site/public/screenshots/context-light.png#gh-light-mode-only)
![Context: what the clients add to every request, by owner](../../site/public/screenshots/context-dark.png#gh-dark-mode-only)

![Cost: measured and estimated cost per model](../../site/public/screenshots/cost-light.png#gh-light-mode-only)
![Cost: measured and estimated cost per model](../../site/public/screenshots/cost-dark.png#gh-dark-mode-only)

### Live

**Live** lists the sessions with activity in the last minutes, the most recently active first: source, project, branch, model, requests, the cost so far, the context size and its share of the context window, the running subagents and the time of the last event in the [time zone](#time-zone). The figures are totals of the whole session with its subagents, as in [`agentlens status`](live.md). A `~` marks a cost that the client did not report in full (a part is estimated, or a request has no price) and a number of subagents that is judged by their recent activity; `n/a` marks a value that is not known, for example the subagents of a source that records no runs or the share of a model with an unknown window.

The list updates 15 seconds after the previous answer arrived, never two updates at a time, and only while the view is open: the updates pause while the window is hidden and start again at once when it is visible. Nothing runs in the background. An update leaves the table and its sorting in place and shows its time above the table; if it fails, the last list stays, the error is shown and the next update runs as planned. **Refresh** updates at once. The sources and the project of the filter bar apply, the period and the roles do not. The setting **Live view: minutes** on **AgentLens › Display** is 5, 15 (default), 30 or 60 minutes; it applies at once and is remembered on this machine. Without an active session the view says so.

### Top tips

The Advice view opens with **Top tips**: one card per change that would save at least 0.5 % of the period's cost, in rank order. A card shows the headline, the saving (`~$` with its share of the cost, or the tokens when no prices are known), the confidence (measured, estimated or inferred, with a link to the glossary), the action and the targets with "+N more" when the list is cut. Where the client documents the syntax, a target lists ready steps (client, file and change) with a **Copy** button that puts the file and the change on the clipboard and shows "Copied" for two seconds; if the clipboard is refused, the text is shown selected instead. The application never writes the file itself. **See the finding** scrolls to the finding below. Findings under the threshold are counted in one line and stay listed below; without any tip the view says so.

The Sources view shows the top tip in a card above the source cards (headline, saving and a link to the Advice view). It shows nothing when there is no tip, and stays silent when the tips fail; the error appears on the Advice view.

### Budgets

With a [`budgets.json`](budgets.md), the Cost view starts with a section **Budgets**: one entry per budget with its name, the first and last day of its current window, the cost so far of the amount, a bar with the share used and the cost projected to the end of the window. `~` marks an estimate (the projection always is one) and `n/a` a value that is not known. A budget in `warning` or `exceeded` carries a tag with that word; above 100 % the bar stays full and the text shows the real share. The entry also names the unpriced requests, premium requests and AI credits of the budget. The period, sources, project and roles of the filter bar do not apply to budgets; **Refresh** reads the file and the sessions again. A budget is set in the file, not in the application. A broken file shows its error in the place of the section, and the cost table below still works. Without a budget there is no section.

### Cost per day

**Group by › Day** on the Cost view shows one bar per day, oldest first: the measured cost is solid, the estimated cost hatched, and the total of the day stands at the end of the bar. A day without requests is a bar without length. The table below lists the same days with the requests, the input, cache read, cache write and output tokens, the cost and, where a day has them, premium requests and AI credits; the export writes these rows. The days are those of the [time zone](#time-zone), and the rows are those of [`agentlens cost --by day`](analyses.md#cost). A day has no commits or pull requests: they belong to sessions.

### Flow: Calls

The **Calls** tab of the Flow view shows which agent started which in the period: one row per relation, without a drawing. A row has the caller (**From**: the main agent or a role), the started role or forked skill (**To**), the number of runs and of sessions they occurred in, and the requests, tokens (input, cache read, cache write and output together) and cost of the started runs only. The rows come in the order of the command line, the most expensive first, and every column sorts. A `~` marks an estimate and `n/a` a cost without a known price. **Caller unknown** marks a relation whose client did not record who started the runs; they are listed under the main agent. **Export** on this tab writes the Flow analysis as JSON or the relations as CSV (the same columns as `agentlens flow --section calls --format csv`). A period without runs says "No agent runs in the period."

### Flow: Call tree

The **Call tree** tab of the Flow view shows one session as a collapsible tree: the main agent is the root and each run is below its caller. The picker lists the sessions of the period, newest first, and starts with the newest. A row of the main agent or of a run has its name (agent type or skill), model, requests, tokens (input, cache read, cache write and output together), cost and duration; the figures are its own, without those of the runs below it. A `~` marks an estimate and `n/a` a value the client does not record. Between the runs, rows show the skill loads, compactions and groups of tool calls with their name and count. **Caller unknown** marks a run whose client did not record who started it; it is listed under the main agent. A very large tree is thinned (neighboring tool calls and skill loads are merged), and the tab says so.

At the start the root is open, nodes are open down to depth 2, and a node with more than 50 children is closed. Open and close a node with its arrow or with the right and left arrow keys; typing a name moves to its node. The view shows names, sizes, counts and durations only, no content of a session. **Export** on this tab writes the tree as JSON, as `agentlens flow --section calls --session <id> --format json` does. A session without runs says "No agent runs in this session."

### Resources

**Resources** shows the peak memory and the CPU time per session, project, branch or issue (the switch above the table), and below it the 25 commands with the highest peak memory, each with its CPU time and the number of sessions it ran in. Both tables are sortable. The values come from the resource samples of sessions run in [poimen](https://github.com/GravionLabs/poimen); without any sample for the selected sessions the view says that no data was found. A `~` marks an estimate (CPU time always is one) and `n/a` a group without samples. What the peaks mean is in the [glossary](glossary.md).

## Settings

**Settings** at the bottom of the activity bar opens the settings. The **Appearance** page chooses the color mode (Light, Dark or System), the density, the font and the size of the interface; a change applies at once and is remembered on this machine. **AgentLens › Display** chooses the token format, the [time zone](#time-zone) and the minutes of the [Live](#live) view. The size and the token format are the same settings as in [the status bar](#the-status-bar): a change in one place shows in the other.

### Time zone

**Time zone** on **AgentLens › Display** is **System (default)**, the zone of this machine, or an IANA zone such as `Europe/Zurich`. Every time and day in the application is in it: the dates of sessions, skills and events, the period of the header, the date range inputs, the uses per day and the day in the name of an export. A change is saved at once, stays after a restart and runs the analyses again. A saved zone that the system does not know counts as **System**. The demo and the screenshots always show UTC. The command line has [`--tz`](getting-started.md#time-zone) for the same.

## Filters and refresh

The filter bar in the page header, above the view, sets the period, the sources and the project for every view (the [Live](#live) view takes no period). The application keeps the sessions it has read for a few minutes so that switching views is quick; **Refresh** next to the filter bar forgets them and reads the files again. On a narrow window the navigation opens with the menu button in the page header, and the filter bar scrolls sideways.

### Period

The **Period** select offers the last 24 hours, 7, 30 and 90 days, all time and **Custom…**. Custom opens two inputs:

- **Last N**: a whole number greater than zero and a unit (hours or days). The window is counted from now and is recomputed every time you refresh and every time the application starts.
- **Date range**: a start and an end with a time, from a calendar; its presets fill in the same windows as the select. The two instants stay as they are after a restart.

Input that cannot be used (zero or negative N, an end before the start) is explained under the inputs and is not applied; the last valid period stays active. The header of every page names the active window, for example "last 6 hours" or "Oct 1 – Oct 8". The filter bar remembers the choice between runs.

### vs. previous period

The **vs. previous period** switch at the end of the filter bar compares the active period with the window of the same length right before it (also for a custom window; a session that runs across the border counts in both, each time with the requests of that window). It is off by default and remembered with the other filters. While it is on:

- the overview shows cards for sessions, requests and tokens, the cost view cards for measured and estimated cost and unpriced requests, the efficiency view cards for the cache hit rate, the subagent share, failed tool calls and retry loops, and the skills view cards for skill loads and overhead. Each card shows the current value and under it an arrow with the absolute and the relative change;
- the arrow is colored only where a direction is good or bad: green when cost, failed calls or skill overhead fall and the cache hit rate rises, red for the opposite; other changes stay gray;
- `~` marks a change of an estimate, and `n/a` appears where a window has no sessions (or, for the percentage, where the earlier value is 0);
- when the two windows differ in length (for example a period that reaches back before the first session), counts are shown per day and the note under the cards says so;
- the skill table gains a **Change** column with the change of the loads, sortable like the others.

The comparison window is always the previous period; choosing another one is a CLI option (`--against`).

## Tables

Tables are sortable by their column headers. Where a table has a filter (for example the group of the cache efficiency table or the skill and kind columns), it is a filter row under the headers, one field per filterable column, instead of a single search box. Filtering by source is left to the filter bar in the page header. Long tables have a paginator; its rows-per-page list ends with **Show all**.

## Explaining the numbers

Every page has a one-line summary and an **Explain** link that unfolds the details. Terms with a dotted underline and the `?` in table headers lead to the glossary.

## What if removed

The **What if removed** button in a row of the Skills view and of the Unused view (skills, agents and MCP servers) adds the item to a list and nothing else: you stay in the view, and the button reads **Added** for items on the list. The list is kept while the application runs and is not saved.

The Cost view shows the list as chips, one per item, each with a button to remove it, and a table below the cost table: for each item the installations, the requests that carried it, the tokens and the cost the listing added, and a total row. Everything in it is an estimate (a tilde), a cost without a price is `n/a`, and the notes and the warnings (an item that matches nothing installed) are printed under it. The table works together with the what-if model of the same view, and the export of the Cost view writes it as the CLI does (`cost --without`): the CSV holds the without table.

## Export

The **Export** menu in the page header, next to the title of a view, saves it as JSON, CSV or (skills) the HTML report to a file you choose; see [Reports and export](reports-and-export.md#export-from-the-application).

## The status bar

The bar at the bottom shows the running version, the token format, the size of the interface, **Install command line tools** (macOS and AppImage) and **Check for updates**. In a browser it shows a **sample data** badge instead of the last two, because the demo reads no client files.

- **Size:** the magnifier buttons (minus and plus; or `Ctrl` `−` and `Ctrl` `+`, `Ctrl` `0` to reset) scale the whole interface from 70% to 160%. The size is remembered.
- **Token format:** the button next to the size controls switches the token counts in tables, cards and sentences between full (`2,114,305`, the default) and rounded (`2.11 M`); while rounded, a table cell shows the exact count as a tooltip. Charts keep their own compact labels (`2.1M`) in both modes. It is a toggle (`aria-pressed`) and the choice is remembered on this machine. Exports (JSON, CSV, copied values) always keep the exact numbers.
- **Command line tools:** on macOS and in an AppImage the action links `agentlens` and `agentlens-mcp` into `~/.local/bin`, and **Remove command line tools** undoes it. See [Download](download.md#install-command-line-tools-macos-and-appimage).
- **Settings:** the size and the token format are also on the [Settings](#settings) page, under **Appearance › Interface size** and **AgentLens › Display**.
- **Updates:** the check makes a network request only when you click it; if a newer release exists the bar offers **Install and restart**. See [Updating the application](../updater.md).

## From source

```sh
pnpm install
pnpm tauri dev        # the application with live reload
pnpm start            # the frontend alone in a browser, on sample data
pnpm start:demo       # in a browser on the richer demo data (screenshots, live demo)
pnpm screenshots      # writes the pictures of this page from the demo data
```

`pnpm screenshots [name...] [--out <dir>]` runs the demo in headless Chromium with a fixed clock, time zone, locale and window and writes `<name>-light.png` and `<name>-dark.png` to `site/public/screenshots` (the views are `overview`, `cost`, `skills` and `context`). The first run downloads Chromium. A command the demo has no answer for fails the run with its name, and a failed view leaves a picture in `tmp/shots/`. The pictures are committed: take them again when a view changes.

In a browser the application shows sample data (marked in the status bar), because reading the client files needs the desktop shell.
