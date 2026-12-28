# The analyses

Each analysis is a command of the CLI, a view of the [application](application.md) and a tool of the [MCP server](mcp-server.md), and all three show the same numbers (what you can rely on in their output is on the [Compatibility](compatibility.md) page). Every command takes the [filters](getting-started.md#narrowing-down) (`--since`, `--until`, `--source`, `--project`, `--session`) and `--format table|json|csv`; [`budget`](budgets.md) has its own page and ignores these filters.

## Skills

```sh
agentlens skills --since 30d
```

Which skills are used and what they cost in tokens. A skill costs in three ways:

| Column       | Meaning                                                                                                          |
| ------------ | ---------------------------------------------------------------------------------------------------------------- |
| **load**     | tokens the skill content added to the context when it was loaded                                                 |
| **carry**    | the loaded content sent again with every later request until the context is compacted                            |
| **baseline** | name and description of the skill, sent with every request of the clients that list it, used or not              |
| **overhead** | baseline + load + carry                                                                                          |

**Uses** counts how often the skill was loaded, and the `triggers` in the JSON say by whom: `model` (the client's skill tool), `user` (you typed `/name`; the client then puts the skill text into the conversation without a tool call, and that text is the load) or `nested` (another skill loaded it; only an OpenTelemetry export reports this). A skill is also in use when the model reads its files (the Read, Glob and Grep tools) or runs a script from its folder (`bash <skill folder>/scripts/…`) without loading it, so these tool calls are counted as **file uses** next to the loads. Only the skill name is kept for them, never the command or the path. Looking after a skill does not count: listing, printing, copying, searching or committing its files in a shell, and editing them. A session that edits a skill does not count its file uses either, because what it reads and runs there is part of that work. A folder that is only called `skills` in another project is ignored, because file uses are counted for installed skills only. A skill with file uses is not listed as unused.

This is a signal, not proof: a model that reads a skill's file may not follow it, and a script may be run for another reason.

Two columns are often zero, and that is normal: `user` is zero when you let the model pick the skills and never type `/name`, and `attributed` is only filled from an OpenTelemetry export. Built-in commands such as `/clear` or `/model` are no skills and do not count; a typed command that is not an installed skill is listed under *ignored commands*.

Clients that attribute usage to a skill itself (Claude Code through an [OpenTelemetry export](../telemetry.md)) add an `attributed` column with the measured tokens of those requests. The **follow-on** columns count what happened after the skill until the next user turn, skill or compaction.

**In a period** (`--since`, `--until`) every load, file use and request counts by its own time, whatever the start and end of its session. A skill that was loaded before the period and is still in the context has the carry (and the follow-on) of the requests in the period, but no use and no load there; an edit of a skill before the period still keeps the file uses of that session from counting. The signals of a load count with the load, calls, errors and retry loops by their own time. The number of sessions is that of the sessions with something in the period, so a session can count in two periods.

The `quality` object of every skill holds signals of how the work went after its loads. They count loads of the main agent only (loads inside a subagent get no signals until every subagent run has its own identity) and are signals, not proof: they show where to look, not that a skill is bad.

| Signal | Meaning |
| :-- | :-- |
| `repeat_loads` | loads of a skill that the main agent had already loaded in the same session with no compaction in between (any trigger: the body is in the context twice) |
| `misfires` | model loads whose follow-on window ends at a user turn and holds no tool call and no file use of the skill; a window that ends at another skill load (a dispatch) or at a compaction is work, and a window that ends with the session is undecidable and not counted |
| `compactions_soon` | loads whose follow-on window ends at a compaction |
| `follow_on_calls`, `follow_on_errors` | all tool calls in the follow-on windows and those that failed (an unknown outcome is no error) |
| `baseline_calls`, `baseline_errors` | the tool calls of the same sessions outside the skill's follow-on windows, to compare the error rate after the skill with the rest of its sessions |
| `follow_on_retry_loops` | retry loops (see **Retry loops** below) whose first call lies inside a follow-on window |

A skill that only the user started is one with `triggers.user` above zero and `triggers.model` zero.

## Advice

```sh
agentlens advise --since 30d
```

What to change to save tokens, made from the skill numbers above. No model is involved: the same sessions always give the same findings, and each one has a fixed explanation, a general action and the numbers it rests on, with the tilde for an estimate.

**In a period** the findings count its requests only, so no saving is above the cost of the period, which is the total of [`cost`](#cost) for the same filters. The session around the period stays known: **Context size**, **Context hygiene** and **Cache expiry** compare with the real first or previous request, also when it was made before the period, and a retry loop counts in the period of its third call. **Context hygiene**, **Stuck sessions** and **No outcome** judge the sessions that end in the period, each by all its requests, calls and files; their tokens and savings are still those of the requests in the period.

| Finding                    | What it lists                                                                                                               |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| **Unused skills**          | installed skills that were neither loaded nor used through their files, nor still carried from a load before the period, what their listing cost, and its share of all listings |
| **Listed but loaded by hand** | installed skills that were never loaded but whose files were read or run (a stack skill that another skill opens), what their listing cost per request and in total, and how often their files were used; that it was another skill who asked is inferred |
| **Costly descriptions**    | the descriptions that take the most tokens per request, and what shortening them to about 40 tokens would have saved        |
| **Used but not installed** | skills that were loaded but are not installed now (renamed, removed, built into the client or supplied by a plugin)         |
| **Large skill bodies**     | loaded bodies that stay in the context and are sent again with every later request                                          |
| **Work on a large context** | the skills after which the work ran on the largest context per request                                                     |
| **Costly MCP servers** | per MCP server, its static context (instructions, tool listing and tool definitions) per request and in total next to the number of its tool calls, ranked by tokens per call; heavily used servers are listed too, the point is the ratio. Only servers whose context the client reports (Claude Code) |
| **Context size**           | the average context of a request, the share of requests above 200,000 tokens, the share of requests that subagents made, and the sessions with the largest context (all measured where the client reports it) |
| **Retry loops**            | per client and tool, the retry loops (three or more identical calls in a row whose first two failed), their calls and sessions, the input most often repeated, and the input tokens of the requests that issued the retries (not the first attempt); names a failing hook run inside a loop |
| **Model mix**              | per client, the small requests (fewer than 500 output tokens and fewer than 50,000 tokens of input) on the costliest model (highest list input price among the priced models that ran), next to the next cheaper model that ran in the same client: requests, small requests, the share by subagents, tokens and the estimated saving. Not shown below 20 small requests, below a saving of 5% of the period's cost, or when the client ran one priced model only. A client whose models have no list price is ranked by the measured AI credits per weighted input token instead: the costliest model has the highest rate, the row shows no saving in USD (credits are not USD), and it needs 20 small requests whose credits are at least 5% of the client's credits |
| **Context hygiene**        | the sessions that carried their context on after the task was done: near the limit of the context window without a compaction, compacted at least twice, or never compacted while the average context grew at least 3 times (`CONTEXT_GROWTH_FACTOR`) from the first to the last quarter of its main-agent requests, with at least 20 requests (`MIN_GROWTH_REQUESTS`) and a late average of at least 50,000 tokens (`MIN_GROWTH_LATE_TOKENS`). Per session its main-agent requests, the peak context, the compactions, the clears (a `/clear` that Claude Code recorded, measured; for the other clients a session that began at most 60 seconds after another of the same client, project and branch ended, estimated with a tilde; sessions of an unattended queue run on other branches and are not counted), whether it came near the limit, and the average context before a compaction against the context at the start (for a growth: the early and the late average). Not shown below 3 sessions or below a saving of 5% of the period's cost (of the period's tokens when no price is known) |
| **Delegation**             | per client (Claude Code, OpenCode, Copilot CLI) with a subagent share below 5% of its requests and at least 20 main-agent requests of 200,000 tokens of input or more: its requests, large-context requests, subagent requests and subagent share, then the 10 sessions with the most large-context requests with their subagent requests, and the share of the period's requests that ran on a large context. No saving is estimated |
| **Stuck sessions**         | sessions that ran long without progress: no commit and no pull request, at least 100 main-agent requests and at least 3 times the median of main-agent requests per session (of the sessions that end in the period), and either at least 10 failed tool calls at a rate of 20% of the calls with a known outcome (calls without an outcome count as neither), or one file written at least 5 times (writing tool calls per path; regions are not looked at, no file content is read). Per session (the 10 with the most tokens) its main-agent requests, the rate of failed tool calls, the most often rewritten file ("one file written 9 times"), commits and pull requests (none) and its tokens; the finding carries the listed sessions' share of the period's tokens. The signal is a proxy from the order and outcome of tool calls, not proof. Sessions of VS Code Copilot and OpenTelemetry are not judged. No saving is estimated |
| **No outcome**             | the sessions with at least 20 main-agent requests (`NO_OUTCOME_MIN_REQUESTS`) and at least one written file (`NO_OUTCOME_MIN_FILES_WRITTEN`) that have no commit and no pull request (Claude Code, OpenCode, Copilot CLI): per session its main-agent requests, the files written and its tokens, largest first, the top 10, and the share of the period's tokens of all listed sessions. Not shown below 3 sessions (`MIN_NO_OUTCOME_SESSIONS`) or below 5% of the period's tokens (`MIN_NO_OUTCOME_SHARE`). Commits and pull requests read from tool calls are a lower bound, a commit made by the user or by a later session is not seen, and a session that only explored is listed when it wrote a file; a session is judged by itself. Sessions of VS Code Copilot and OpenTelemetry are not judged and a note names them. No saving is estimated |
| **Cache expiry**           | per session, the main-agent requests of Anthropic models that came more than the session's cache lifetime after the previous main-agent request and wrote more tokens than they read: the context was written again at the write price instead of being read. The 10 sessions with the largest saving, with the number of such requests, the range of the pauses, the tokens written again and the lifetime. Requests of other models and requests without a timestamp (or right after one) are skipped and counted in a note |
| **Skill quality**          | skills whose signals pass a minimum (see the table below): loaded again into the same context, loaded by the model without any work after, only ever started as `/name`, followed by failing calls, a retry loop or a compaction; per skill the passing signals in words and the saving. Signals count loads by the main agent only and are hints, not proof; a skill can also appear in **Costly descriptions** or **Large skill bodies**, and the savings are not additive |

Every sum is also given as a share of all tokens of the period (`share_of_total_tokens`, input, output and cache together), so that a small share is not read as the main lever (the carry of **Large skill bodies** now has a sum and a share too; the skill report's `totals` holds the period's request, subagent and context numbers): the descriptions of all installed skills are often well under 1% of the tokens, while the size of the context decides the rest. The **Context size** finding is that scale: it ends with the fixed advice to start new work in a fresh session, to clear the context between tasks and to delegate exploration and review to subagents, whose context stays separate.

### Ranking by impact

Every finding has an *impact*: what its action could have saved in the period (`saving`, in tokens), the same in USD (`saving_usd`) and a `confidence` (`measured`, `estimated` or `inferred`). The saving is what the action saves, not what the finding is about: the **Context size** finding is about all the context of the period, its saving only the part a fresh session would have avoided. The findings come sorted by `saving_usd`, largest first, and `rank` numbers them from 1; equal savings keep the order of the table above. Findings without a saving come last, in that order.

| Kind | Saving | Priced as | Confidence |
| :-- | :-- | :-- | :-- |
| **Unused skills** | the listing tokens of all unused skills (= `total`) | cache read | measured if all listings were measured, else estimated |
| **Listed but loaded by hand** | the listing tokens (= `total`) | cache read | as above |
| **Costly descriptions** | what shortening to 40 tokens would have saved (= `total`) | cache read | estimated |
| **Large skill bodies** | per skill, the body above 2,000 tokens (the average size of its loads, with those before the period that it still carried) times the requests that carried it | split like the skill's own carry into cache read and uncached (priced as input) | estimated |
| **Costly MCP servers** | per server, its static context in the (client, project) groups in which none of its tools was called; a group with a call saves nothing | cache read | measured if the sizes were, else estimated |
| **Context size** | per session, on every main-agent request of at least 200,000 tokens, the input above the size of the session's first main-agent request (never below 0); the sessions of **Context hygiene** are left out when that finding is shown | each request in its own input : cache read : cache write ratio, with its own model (a model without a price at the period's average) | inferred |
| **Retry loops** | per client and tool, the input of the requests strictly between the first and the last call of each loop (the first attempt is not counted; a subagent request inside the span is) | each request in its own input : cache read : cache write split, with its own model (a model without a price at the period's average) | inferred (it assumes that fixing the cause avoids the retries) |
| **Model mix** | per client, for each small request on the costliest model, its cost on that model minus its cost on the next cheaper model that ran in the client (both from the price table, on the request's own tokens); for a client without list prices, the ratio of the two models' measured AI credits per token | none: it saves cost, not tokens (`saving` 0); requests of a model without a price are not in it and a note counts them. Without a list price: the models of the client ranked by measured AI credits per weighted input token, no USD saving | inferred (it assumes the cheaper model could have answered) |
| **Context hygiene** | per listed session, on every main-agent request, the input above the size of the session's first main-agent request (the quantity of **Context size** without its 200,000-token threshold); **Context size** then leaves out the requests of these sessions, so nothing is counted twice | each request in its own input : cache read : cache write ratio, with its own model (a model without a price at the period's average) | inferred (it assumes the work could have started fresh at that size) |
| **Delegation** | none (`Impact::none()`: `saving` 0, `saving_usd` null) | – | – |
| **Stuck sessions** | none (`Impact::none()`: `saving` 0, `saving_usd` null): what a fresh, hypothesis-driven session would have cost cannot be counted. The finding carries `total` (the listed sessions' tokens) and `share_of_total_tokens`, which are not additive with **Retry loops** or **Context size** | – | – |
| **No outcome** | none (`Impact::none()`: `saving` 0, `saving_usd` null): the work was not wasted, it was not finished in the session | – | – |
| **Cache expiry** | per expired request, its cache-write tokens | its own model: cache-write tokens times (write price minus read price); a model without a price is left out of the USD and a note counts it | inferred (the action shrinks the rewrite, it does not prove that it would not have happened) |
| **Skill quality** | per skill, `(repeat loads + misfires)` times its average load and carry per load, and for a skill only started by `/name` its listing; errors, retry loops and compactions after a skill have no saving, and a skill listed only for them ranks after all skills with a saving | the load part as cache write; the carry part split by the skill's own cache read : uncached ratio (cache read and input); the listing as cache read; all at the period's average prices | inferred |
| **Used but not installed**, **Work on a large context** | none (`saving` 0, `saving_usd` null) | – | – |

`saving_usd` is always an estimate, computed from the [price table](#cost) and never reported by a client, so the CLI and the application show it with a tilde. Where a finding knows its requests (**Context size**, **Retry loops**, **Context hygiene**), each request is priced with its own model; a request whose model has no price is priced with the period's average price per token class, split in its own ratio, and a note says how many were. The others are priced with the period's average price per token class (input, cache read, cache write), each class weighted with its tokens over all priced requests. Requests without a price are left out of those averages and a note says how many. So `saving_usd` is null only when the period has no price at all, and then for every finding. Without any price `saving_usd` is null and the order falls back to the tokens weighted by class: input 1, cache write 1.25, cache read 0.1.

An `inferred` saving rests on an assumption: for **Context size**, that the work on the large requests could have run in a fresh session that started at the size of the session's first request. The constants are `DESCRIPTION_TARGET_TOKENS` (40), `BODY_TARGET_TOKENS` (2,000), `LARGE_CONTEXT_TOKENS` (200,000), `MANY_COMPACTIONS` (2), `CONTEXT_GROWTH_FACTOR` (3.0), `MIN_GROWTH_REQUESTS` (20), `MIN_GROWTH_LATE_TOKENS` (50,000), `MIN_HYGIENE_SESSIONS` (3), `MIN_HYGIENE_SHARE` (5%), `CLEAR_PROXY_SECONDS` (60), `DELEGATING_SOURCES` (Claude Code, OpenCode, Copilot CLI), `DELEGATION_MAX_SHARE` (5%), `MIN_DELEGATION_REQUESTS` (20), `STUCK_MIN_REQUESTS` (100), `STUCK_REQUEST_FACTOR` (3), `STUCK_ERROR_RATE` (20%), `STUCK_MIN_ERRORS` (10), `STUCK_REPEATED_WRITES` (5), `NO_OUTCOME_MIN_REQUESTS` (20), `NO_OUTCOME_MIN_FILES_WRITTEN` (1), `MIN_NO_OUTCOME_SESSIONS` (3), `MIN_NO_OUTCOME_SHARE` (5%), `CACHE_TTL_5M` (5 minutes) and `CACHE_TTL_1H` (60 minutes) and the weights `INPUT_WEIGHT`, `CACHE_WRITE_WEIGHT` and `CACHE_READ_WEIGHT` (1, 1.25 and 0.1). The CLI table puts the rank before each finding and its saving below the title (`Could save ~$1.23 (~45,678 tokens, estimated).`); `--format csv` repeats `rank`, `saving_tokens`, `saving_usd` and `confidence` on every row.

**Skill quality** lists a skill when at least one signal passes its minimum (constants in `analyzers/advice/skill_quality.rs`):

| Signal | Passes when | Saving |
| :-- | :-- | :-- |
| Repeat loads | `repeat_loads` at least 1 (`MIN_REPEAT_LOADS`) | yes |
| Misfires | `misfires` at least 2 (`MIN_MISFIRES`) and at least 20% of the skill's model loads (`MIN_MISFIRE_SHARE`) | yes |
| Only started by `/name` | at least 3 user starts (`MIN_USER_ONLY_STARTS`), no model load, skill installed | yes (its listing) |
| Errors after it | at least 5 failed calls after it (`MIN_FOLLOW_ON_ERRORS`) at 2 times (`MIN_ERROR_RATE_FACTOR`) the failure rate of the rest of its sessions; a rest without failures passes with 5 | no |
| Retry loops after it | at least 1 retry loop that begins after it (`MIN_FOLLOW_ON_RETRY_LOOPS`) | no |
| Compaction soon after | at least 2 (`MIN_COMPACTIONS_SOON`) and at least 25% of its loads (`MIN_COMPACTION_SHARE`) | no |

Items are sorted by saving (skills with a saving signal first), then by the number of passing signals, then by name; the top 10 are listed and `count` is all listed skills. The signals come from the order of events and say that something may be wrong, not that it is.

**Cache expiry** rests on the cache lifetime (TTL) of the session: `CACHE_TTL_1H` (60 minutes) if any of its requests wrote tokens with the 1-hour lifetime (`Usage.cache_write_1h`, which Claude Code reports as `cache_creation.ephemeral_1h_input_tokens`), else `CACHE_TTL_5M` (5 minutes). The lifetime is read from the client's own report where it gives one (Claude Code) and assumed to be 5 minutes elsewhere. A request is expired when it is not the first main-agent request of its session, its model starts with `claude`, it and the request before it have a timestamp, the pause is longer than the lifetime, and `cache_write` is larger than `cache_read`; subagent requests are ignored and a compaction in between does not matter. This saving prices every written token at the 5-minute price although writes with the 1-hour lifetime cost more, so the saving of a 1-hour session is a lower bound. **Context size** counts the volume of a large context, **Cache expiry** the price difference of writing it again: both can name the same session, and their savings are not additive.

A finding says what it cannot know: a skill that is needed only now and then may be worth keeping although it shows up as unused, and the work after a skill is activity, not cost the skill caused. The CLI prints the findings as a table (`--format json` and `--format csv` have all of them), the application has an **Advice** view, and the [MCP server](mcp-server.md) has an `advice` tool, so an agent gets the findings and only has to explain and act on them.

## Tips

```sh
agentlens tips --limit 5
```

The few [advice](#advice) findings that pay most, said in one line each. A tip is a view over a finding, computed from the same sessions, never written by a model: the same sessions give the same tips.

- **Threshold.** A finding with a saving becomes a tip only if its saving is at least `MIN_TIP_SHARE` (0.5 %) of the period's cost (`period_cost_usd`, the total of [`cost`](#cost) for the same filters). Without any price the share is taken of the tokens of the period weighted by class (input 1, cache write 1.25, cache read 0.1). The findings below are counted in `below_threshold`; findings without a saving are no tips. `--limit` (default 5) caps the list; the tips keep the order of the findings.
- **Targets.** A tip lists the first `TIP_TARGETS` (3) items of its finding, and `more` counts the rest. The headline is a fixed sentence per kind with the numbers; estimates carry a tilde, and the USD saving is always an estimate.
- **Steps.** Where the client documents the syntax, a target carries a ready step (`client`, `file`, `change`); every other finding and client has the general `action` only. Today only Claude Code has steps: for an unused skill or one that is listed but loaded by hand, add `disable-model-invocation: true` to the front matter of its `SKILL.md` ([documentation](https://code.claude.com/docs/en/skills); the skill stays usable as `/name` and leaves the listing; skills supplied by plugins get no step); for a costly MCP server, move it from the user scope (`~/.claude.json`) to the `.mcp.json` of the projects that call it ([documentation](https://code.claude.com/docs/en/mcp)).

`--format json` prints the report (`period_cost_usd`, `threshold`, `tips`, `below_threshold`), `--format csv` one row per target (`rank`, `kind`, `target`, `saving_tokens`, `saving_usd`, `confidence`, `step`). The [MCP server](mcp-server.md) has a `tips` tool and a `tips` prompt.

### Did a change pay off

```sh
agentlens tips --changed-at 2026-10-01
```

Name the date of a change and AgentLens compares the tips from before it with the same findings after it. Nothing is stored: the windows come from the date.

- **Windows.** The window after is `[changed_at, until)` (`--until`, default now); the window before has the same length right before the date. The sessions are read once and split by the rule of the [trend](#trend): a session that runs across the date counts in both windows, each time with the requests of that window. `--since` is ignored with a warning, since the date defines the windows; `--source` and `--project` apply to both. `--changed-at` takes the forms of `--since`. A date in the future, or fewer than 1 day between the date and `until`, is an error.
- **What is checked.** The tips of the window before (same threshold and `--limit`), each against the finding of the same kind after the date; a finding that is gone has a saving of 0. Findings that are tips only after the date are listed as `new`, without a verdict.
- **Verdict.** It compares the saving per 1,000 requests (in USD, or in tokens weighted by class where a window has no price), so a busier window with the same saving per request is `unchanged`. `improved` if the value dropped by at least `CHECK_CHANGE` (20 %), `worse` if it rose by at least 20 %, else `unchanged`; a finding that is gone after the date with enough data is `improved`. With fewer than `MIN_CHECK_REQUESTS` (50) requests in either window the verdict is `too-little-data`. The values per day are shown next to it but do not decide.
- **Targets.** Each of the (up to three) targets of a tip is `resolved` if its name is not among the items of the finding after the date, `open` if it is, and `unknown` if it is not listed but the items of the finding are cut (it may be beyond the top). The summary reads "2 of 3 resolved".

`--format json` prints `windows` (`current` is after the date, `against` before it), `checks` (the `tip`, `unit` (`usd` or `tokens`, the unit of the per-1k and per-day values), `before_per_1k`, `after_per_1k`, `before_per_day`, `after_per_day`, `change_pct`, `verdict` and `targets`) and `new`; `--format csv` has one row per target (`rank`, `kind`, `verdict`, `target`, `status`, `unit`, `before_per_1k`, `after_per_1k`, `change_pct`).

## Context

```sh
agentlens context --kind tools      # tools, instructions, agents, skills or all
```

What the clients put into the context besides the conversation. Columns: `kind` (tool listing, tool definition, MCP instructions, agent listing, skill listing, instruction file), `owner` (an MCP server, `built-in`, or a file path), `items` (distinct items, once per session), `tokens` (the estimated size of those items), `requests` (main-agent requests that followed them) and `overhead` (tokens times requests, estimated). The measured size of the first request of a session bounds everything static. Only Claude Code reports these items today; other sources are listed as not available.

**In a period** `requests` and `overhead` count the main-agent requests made in it, also for an item that was announced before it. An item is listed if such a request carried it or it was announced in the period. The first request of a session counts in the period in which it was made; no later one takes its place.

### Why the skill listing is larger than the skill baseline

`context --kind skills` shows what the client reported it sent as the skill listing (Claude Code); **Skills** and **Advice** compute a *baseline* from the skill files AgentLens finds. The listing is several times larger, and that is mostly a matter of what is in it, not of a wrong estimate. In one set of about 80 sessions the initial listing held a median of 71 skills and about 24 KB (roughly 6,000 estimated tokens), while the installed skills AgentLens had files for were only around a quarter of those bytes. The rest were skills that no file in the folders AgentLens reads describes: the client's built-in skills (the same eleven in every listing), skills supplied by plugins (long descriptions, about 850 bytes each) or by the account, and skills from places outside the scanned folders. The advice findings that rest on the baseline say this next to their numbers when the client reported a listing. For the exact size of the descriptions of the skills you do have, use `--exact`; the part of the listing without a file cannot be shrunk from AgentLens, only by disabling those skills in the client.

## Unused

```sh
agentlens unused --days 30          # --all also lists items that were used
```

`--days` is ignored when `--since` is given; with `--until` the period is counted back from that point instead of from now (`agentlens unused --days 30 --until 2026-10-01`).

Installed skills (loaded or used through their files), agents (`.claude/agents`, `.github/agents`, `.opencode/agents`) and configured MCP servers that were not used in the period, with what they cost while idle. The idle cost is the estimated baseline tokens times the requests that carried the item; for MCP servers it comes from the context items the client reports, so servers of other clients show `unknown`. MCP configuration files are read for server names only.

Uses and requests count by their own time, also in a session that started before the period. A skill that was loaded before the period and that a request in it still had in its context is **not unused**, although it has 0 uses: it is left out, and `--all` lists it as `0 (carried)` (`carried` in the JSON and CSV).

**Referenced by.** For an unused skill, the table lists the installed agents, commands (`.claude/commands`, `.opencode/commands`, `.github/prompts`) and other skills whose own files contain its exact name, for example the phases of a workflow agent. Such skills are ranked after the others, and **Advice** marks them the same way. The files are only searched for the name; nothing else is read or stored. A mention does not prove that the skill is used, only that something is meant to use it, and a short, common word as a skill name can be mentioned in ordinary text. Commands shipped by plugins are not searched.

## Flow

```sh
agentlens flow --section growth     # growth, errors, hooks or calls
```

How sessions unfold.

**A period selects what happened in it** (`--since`, `--until`), by the time of each request and event:

- *Growth* has a row for every session with something in the period and a main-agent request before its end. Requests and compactions are those of the period. The first, last and largest context size, the near-limit mark and the files are those of the whole session: they belong to the period in which the session ends. A session that does not end in the period shows them as `n/a` in the table and the application and empty in the CSV; the JSON keeps them and says `ended_in_period` = false.
- *Errors* counts the calls of the period. A retry loop counts in the period of the call that completes it (the third), with all its calls up to the end of the period.
- *Hooks* counts the runs and permission prompts of the period. A client is only "not available" when its sessions record neither at any time.
- *Calls over a period* counts a run when it has a request in the period, or when it has no request at all and started in it, and only the requests of the period. A role that did not run itself but started such a run is still a node, with 0 runs.
- The *call tree* of one session is always complete: a period never cuts it.

- **Growth** lists, per session, the measured context size (input plus cache) of the first, last and largest main-agent request, the size right before each compaction and whether the session came within 90% of the model's limit. The limit is the context window of the model: the bundled documented window (by model-id prefix, such as 1,000,000 tokens for Claude Opus 4.6 and later and 200,000 for Claude Sonnet 4.5) or the one of your [`prices.json`](#cost). For a model without a window, or a session that exceeds it, the largest size at which that model was compacted is used instead (marked `observed-compaction` in JSON); a model with neither is never near the limit. It also counts the distinct *files* a session wrote and read (`files_written`, `files_read` and `files_measured` in the JSON and CSV; also on each row of `sessions`, the MCP tool `sessions` and the header of the timeline view): a scope signal, where a session that wrote 24 files was broad. A count from tool calls has a tilde (a lower bound), a source that records none shows `n/a` (`null`, an empty CSV field), never 0; only counts are reported, never a path. [What each client records](sources.md#files-of-a-session).
- **Errors** counts failed tool calls per tool. A call without a recorded outcome is `unknown`, never an error. A **retry loop** is three or more adjacent identical calls (same tool and input summary) where the first two failed; calls without an input summary cannot be compared. Shell calls are compared by program name only, because arguments are never stored.
- **Hooks** sums hook runs, failures and runtime per hook type and counts permission prompts with the time until the answer (including time you were away). It needs events the client records (Copilot CLI today).

- **Calls** (`--section calls --session ID`) prints the *call tree* of one session: the main agent as the root, every agent run under the run that started it (siblings in the order of their start), a forked skill as a `forked-skill` node named by its skill. A node shows its role (the key of the `efficiency` roles table), agent type, depth, model, start, duration (`n/a` without an end) and its own figures: requests, input, cache read, cache write and output tokens, and cost with measured and estimated apart (`usd_measured`, `usd_estimated`; a tilde marks an estimate). For the root these are the requests that belong to no run. A run whose caller is unknown (the client does not say, or the caller is not in the session) hangs under the main agent with `linked: false`. Under each agent the tree also holds *detail nodes*, in the order they happened and between its child runs: a `skill-load` node per skill load (`name`, `trigger`, `tokens_estimated`, the estimated tokens of its content, never measured), a `compaction` node per compaction, and a `tool-calls` node per run of consecutive calls of one tool by that agent (`name`, `count`, `failed`, `duration_ms` summed where known; the CLI prints `Read x3`). A skill load, a compaction, a child run or a call of another tool ends a group. Detail nodes carry no requests, tokens or cost, so the agent nodes keep their figures and the sums over the tree stay the session's totals. An event whose run is not known (`agent_id` absent: a source that does not tie that kind of event to a run, or a run that is not in the session) is shown under the main agent; compactions are recorded for the main agent only. A session with more than `MAX_NODES` (500) nodes is thinned: every agent, forked-skill and compaction node stays, neighboring detail nodes of an agent are merged into one `tool-calls` or `skill-load` summary node (without `name`), and if that is not enough all detail nodes of an agent of one kind into one. `thinned_from` says how many nodes the tree had before (`null` when it was not thinned). Never the input of a tool call. The JSON has the tree under `call_tree`. It needs exactly one `--session`, and `--source` when several sources have that id. Only names, sizes, counts, durations and timestamps appear, never the description of a run or a prompt. The MCP tool `call_tree` returns the same data.

- **Calls over a period** (`--section calls` without `--session`) prints the *call graph* as a table of edges. A node is the main agent or a role (the key of the `efficiency` roles table: forked skill, else workflow phase, else agent type). An edge goes from the role that started runs to the role of those runs and carries the number of runs, the sessions it occurred in, and the requests, tokens (input, cache read, cache write, output) and cost of the started runs, with measured and estimated apart. Edges are sorted by cost, then by count. A run whose caller is unknown counts on an edge from the main agent marked `linked: false`, separate from the linked edge of the same pair, so a source without caller data contributes edges from the main agent only. The cost of all edges into a role equals that role's row in `efficiency --section roles`. `--role` keeps the sessions that started a run of the role. `--format json` prints `calls` (`nodes` and `edges`), and `--section all` includes it. The MCP tool `flow` and the application return the same `calls`.

CSV holds one table, so it needs `--section` (`growth`, `errors`, `hooks` or `calls`). The `calls` columns are `from`, `to`, `linked`, `runs`, `sessions`, `requests`, `input_tokens`, `cache_read_tokens`, `cache_write_tokens`, `output_tokens`, `tokens_measured`, `usd_measured`, `usd_estimated` and `unpriced_requests`, one row per edge.

## Cost

```sh
agentlens cost --since 30d --by project
agentlens cost --since 30d --by day
agentlens cost --what-if claude-sonnet-5-5
agentlens cost --without skill:grill-me --without mcp-server:github
```

Requests, tokens and cost per model. Cost the client reported (OpenCode) is shown as is; otherwise it is computed from the bundled price table and marked `~`. Add or override prices in `~/.config/agentlens/prices.json` or with `--prices FILE` (per million tokens, keyed by model-id prefix):

```json
{ "my-model": { "input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75, "cache_write_1h": 6 } }
```

A key matches every model id it starts, and the longest key wins. A version without an entry of its own therefore takes the price of its family, and the output says so: **priced as** another version. That is the case when what follows the key is `-` and a number of one to three digits, at the end or before another `-` (`claude-opus-5-9` and `claude-opus-5-9-20261212` priced as `claude-opus-5`). A date (`-20251101`), a suffix that is no number (`-latest`, `-fast`, `[1m]`, `@20251101`) and `-0` (`claude-opus-4-0` is `claude-opus-4`) are not marked, and neither is a cost the client reported. `cost` marks the rows concerned (`(priced as claude-opus-5)`) and prints `Priced as another version: claude-opus-5-9 as claude-opus-5 (12 requests)`; the Cost view of the application does the same. In the JSON and the result of the MCP tool `cost`, `priced_as_models` maps each such model to the key (`priced_as`) and the number of `requests`, and `priced_as` of a row, the total and a session maps its models to their keys; the fields are absent when there is none. The CSV has no column for it. To price such a model on its own, add it to the price file. The same rule applies to the keys of that file.

`cache_write` is the price of a write with the 5-minute cache lifetime, `cache_write_1h` that of the 1-hour lifetime. Where a client reports the split (Claude Code), the 1-hour part of a write costs `cache_write_1h` and the rest `cache_write`; without the split, and for an entry without `cache_write_1h`, the whole write costs `cache_write`. An entry of this file replaces the bundled entry as a whole, so give `cache_write_1h` too when you override a bundled model. The savings of **Context size**, **Context hygiene** and **Cache expiry** and the period's average cache-write price of **Advice** use `cache_write` only.

An entry may also give `context_window`, the model's context window in tokens, which decides the **near limit** flag of `flow` and the **Context hygiene** finding of **Advice**. It overrides or adds to the bundled windows (the documented ones of the Claude models) under the same prefix rule, so the longest matching key wins: to override a bundled window, use its key or a longer one.

```json
{
  "my-model": { "context_window": 128000 },
  "claude-sonnet-4-5": { "context_window": 1000000 }
}
```

An entry with `context_window` and no price field changes the window only: the bundled prices of the model stay, and a model without a price stays unpriced. An entry that states any price replaces the bundled price as a whole, so it needs `input` and `output` and should repeat `cache_write`, `cache_write_1h`, `cache_read` and `above` where the bundled entry has them; it keeps the bundled window unless it gives `context_window`. A version of AgentLens from before this field ignores it in an entry with prices and cannot read a file with an entry that has no price. A file that cannot be read gives `flow` and **Advice** a warning, and they use the bundled prices and windows.

**A period counts the requests made in it**, whatever the start and end of their session: a session that runs over midnight puts each request into its own day, and the cost of adjacent periods adds up to the cost of the whole. This holds for every grouping, `--what-if` and `--without`. What only a whole session has belongs to the period in which the session ends. A session that did not end in the period shows the cost of its requests in the period and is marked (the column *ended in period* of the table, `ended_in_period` in the JSON and CSV); its duration, peak context, commits, pull requests and cost per result are `n/a` in the table and the application and empty in the CSV, while the JSON keeps the values of the whole session. The rows of the other groupings sum the commits and pull requests of the sessions that end in the period, and their cost per result is the whole cost of these sessions, also of their requests before the period. The other analyses and the session list follow the same rule, with two exceptions: the [trend](#trend), also its cards above the Cost view, and `tips --changed-at` still count a session as a whole in the period in which it ends, so their figures of a period can differ.

`--by project|branch|issue|session` groups the cost instead of per model. `--by session` has one row per session: source, project, start, duration, issue, models, requests (and the main-thread ones), peak context (the largest `input + cache read + cache write` of a main-agent request, as in `flow`), the token counts, the cost, the *subagent share* of that cost and what the session delivered: its *commits* and *pull requests* (`commits`, `pull_requests` and `outcome_measured` in the JSON and CSV; a count read from tool calls has a tilde, a source that records neither shows `n/a`, `null` in the JSON, never 0; [what each client records](sources.md#commits-and-pull-requests)). A session without a priced request shows `n/a`, never 0. The grouping by project, branch, issue and session also relates the cost to what was delivered: the rows and the total carry the *commits* and *pull requests* of their sessions summed, and the *cost per commit* and *cost per pull request* (`usd_per_commit` and `usd_per_pull_request` in the JSON and CSV): the whole cost of the sessions that end in the period (measured plus estimated) divided by the count, which without a period is the cost of the row. It is `n/a` when the count is 0, when no session of the row ends in the period or when none of their requests has a price, never a division by zero and never 0. The cost per result has a tilde when a part of that cost is estimated (`outcome_cost_estimated` in the JSON and CSV) or a count was read from tool calls, which is a lower bound (so the cost per result is an upper bound): a squash merge or a commit made outside the session is not seen. A row whose sessions all come from sources without the data (VS Code Copilot, OpenTelemetry) shows `n/a`; in a mixed row the counts leave out those sessions (`outcome_partial` in the JSON), while the cost includes them, and a note under the table says so. `--by model` has none of this: a session with several models delivers once, so its commits cannot be split by model, and the fields are absent. `--top <n>` (default 25, `0` = all) limits the text table; JSON and CSV carry every row (`report.sessions`). The issue number of a session comes from two sources, tried in this order, and the first match wins: the branch name, when a number of 2 to 6 digits starts a `/` segment (`feat/123-title`) or follows `issue-` or `gh-`; then the messages of the `git commit -m` commands the session ran (Claude Code, OpenCode and Copilot CLI), where the first `(#123)`, `Closes #123` or `Refs #123` (or another GitHub closing keyword) counts. A message from a file (`-F`) is not read, and only the number is kept, never the message. Sessions that match neither are `(unassigned)`. Only Claude Code and Copilot CLI record the branch. The JSON says which source matched: `issue_source` (`branch` or `commit`) on each row of `--by issue` (for a row with sessions of both sources, `commit`) and on each session of `--by session`. `--what-if MODEL` recomputes the same tokens with the prices of another model and shows actual cost, what-if cost and the difference per model; requests without an actual price are excluded and counted. `--without KIND:NAME` (repeatable; `KIND` is `skill`, `agent` or `mcp-server`) estimates the tokens and cost that removing an item would have saved in the period: what its listing adds to the requests, and for a skill also its load and what it carried afterwards, each counted once. A skill loaded before the period counts with what the requests in the period carried, not with its load. Each token is priced at the effective input price per token of the request it sits in (the input cost of the request divided by its input plus cache tokens), so the cache mix of that request is assumed to stay; a request without a price is counted apart (`unpriced_requests`) and never priced as zero. Everything is an estimate: the text output has a tilde, the JSON (`without`, next to `report` and `what_if`) carries estimated `Tokens`. A name matches every installation of it, across projects and clients, and the numbers are summed (`installations` and the requests behind them are in the row); MCP server names compare after the same normalization as `unused` (`claude.ai Docs` equals `claude_ai_Docs`), and a name that matches nothing is a warning that names it, not an error. `--without` can be combined with `--what-if`; both reports are in the JSON, and `--format csv` writes the table of `--without` when it is set (otherwise the table of `--what-if`, otherwise the default table). The limits are in the report's `notes`: it assumes the same requests and the same cache mix, counts the listing only, and does not remove the results of MCP tool calls or the work of subagent runs that the item caused. The MCP tool `cost` takes the same list as `without`.

`--by day` has one row per day, oldest first in every format (the other groupings are ordered by cost), with the requests, the tokens per class, the measured and estimated USD, the unpriced requests, the premium requests and the AI credits; the key is the date (`2026-12-27`). The day begins at midnight in the time zone of `--tz` (default: the system's), the same boundary as `uses_by_day` of the skills analysis. A request counts on the day of its own timestamp, not on the day its session ended. The days go from `--since` to `--until` (default: now), without `--since` from the first day with a request, and a day without requests is a row of zeros; a period without any request has no rows. A request without a timestamp counts on the day of its session (its end, or its start), and requests of a session without any time are in a last row `(no date)`; the table says how many of each there are, as does `undated` in the JSON (`requests_dated_by_session`, `sessions_without_time`, `requests_without_date`). So for the same filters the days add up to the total of every other grouping. As by model, there are no commits and pull requests.

GitHub Copilot premium requests are shown separately; they are a plan allowance, not money, so treat Copilot cost as a comparison figure, not an invoice.

GitHub Copilot CLI AI credits are shown apart too: the `ai_credits` field of every row (per model, project, branch, issue, session and day, and in the total), a column in the table, CSV and the application, and the MCP tool `cost`. They are measured (the client recorded them), they are not USD, and they are never added to the measured or estimated cost. A request without credits (the client recorded none, or `0`) shows nothing, not 0; the column appears only when a row has credits. A request with credits whose model has no list price still counts as unpriced for the USD columns.

## Efficiency

```sh
agentlens efficiency --by project
```

The cache hit rate (cache read divided by all input tokens, measured) per session, project or source, and the share of subagents in requests, tokens and cost. Sources that report no cache tokens show `n/a` instead of 0%; cost shares only cover priced requests.

A period counts the requests made in it, so the requests and tokens are those of [`cost`](#cost) for the same filter. In the roles table a run counts when it has a request in the period (a run without any request counts at its start), so a run that crosses a bound counts in both periods. The first request context is that of a run's real first request and counts only in the period it was made in; a later request never takes its place, and a role without such a request in the period shows `n/a` (empty in the CSV, `count` 0 with `measured` false in the JSON). `--role` keeps the sessions that started a run of the role; only their requests of the period count.

The *roles* table has a row per role over the period: runs, requests per run, tokens, cost per run (with a `~` when estimated), the models, the *first request context* (`input + cache read + cache write` of a run's first request, the static part every run pays), the uncached tokens after it (`input + cache write` of the later requests, what the run read) and the hit rate, sorted by total cost. A role is the name of a forked skill, else the workflow phase, else the agent type; the main agent is the row `main` and a run without any of the three is `(unknown)`. The context columns are means per run over the runs with requests; a run without requests (a workflow container, say) counts in `runs` and adds no cost. `--section all|cache|roles` (default `all`) filters the text, and `--format csv` needs `--section cache|roles` because it holds one table.

## Compare

```sh
agentlens compare --since 30d
```

The clients side by side over the same sessions: sessions, requests, tokens, cache hit rate, tool calls and error rate, skill invocations and their estimated overhead, and session time (first to last event, so idle time is included). A value a client does not record is `n/a`.

A period counts the requests, tool calls, skill loads and skill overhead of what happened in it, so the requests and tokens are those of [`cost`](#cost) for the same filter (input here includes the cache tokens). *Sessions* are those with an event in the period, so one can count in two periods. Session time is that of the whole sessions that end in the period.

## Trend

The current period next to a comparison window, with the change of every figure. `agentlens trend [--against SINCE..UNTIL]` prints it (the MCP tool `trend` returns the same data).

```sh
agentlens trend --since 7d                              # the last 7 days against the 7 before
agentlens trend --since 2026-10-01 --against 2026-09-01..2026-09-15
agentlens trend --format csv                            # one row per figure, two per skill
```

The table has the columns group, figure, before, after, change and change %; the skill rows come last. An estimate carries a tilde (`~`), a missing change is `n/a`, and a note line says when the values are per day. `SINCE` and `UNTIL` take the same forms as `--since`; a malformed `--against` or one that overlaps the period is a usage error. The global filters (`--since`, `--until`, `--source`, `--project`, `--session`) apply to both windows.

- **Windows.** The current window is `[since, until)` of the filters; without `since` it is the last 30 days, without `until` it ends now. The comparison window is, by default, the window of the same length right before (`[since - length, since)`); it can be given explicitly. Overlapping windows are an error.
- **Boundary rule.** Each window counts what happened in it, the same rule as the [period filter](getting-started.md#narrowing-down): a request made exactly at `since` is in the current window, one made exactly at `until` is in the next one. The requests, tokens and cost of two adjacent windows add up to those of the whole span. The number of sessions does not: it is the number of sessions with a request in the window, so a session that runs across the border counts in both.
- **Normalization.** When the two windows differ in length, `normalized` is `true` and every count and amount is compared per day (figure divided by the length of the window in days). Rates (cache hit rate, subagent share) are compared as rates and never normalized. With equal lengths the values are absolute.
- **Delta.** Each figure has `before` (comparison window), `after` (current window), `change` (`after - before`), `change_pct` (in percent of `before`) and `measured`. `change` is `n/a` when either window has no sessions, never a 100 % drop; `change_pct` is `n/a` when `before` is 0; `measured` is true only if both values were measured, so a change of an estimate is an estimate.
- **Figures.** Volume (sessions, requests, subagent requests, tokens, context tokens, large-context requests), cost (measured and estimated USD kept apart, unpriced requests), efficiency (cache hit rate, subagent request share), errors (tool calls, failed calls, retry loops) and, per skill, loads and overhead tokens. A skill counts in a window if it was loaded in it, or loaded earlier and still carried by a request in it (then with its carry and 0 loads); one in a single window has the status `new` or `gone`; the skills are sorted by the size of the change of their overhead tokens, then by name.

## Resources

What the sessions used in memory and CPU, from the [resource samples of poimen](sources.md#resource-samples-of-poimen). `agentlens resources` prints it (the MCP tool `resources` returns the same data); the application shows it in its Resources view.

```sh
agentlens resources                                     # by session, the 25 largest
agentlens resources --by project --since 30d            # or --by branch, --by issue
agentlens resources --by issue --top 0 --format json    # every command in the report
agentlens resources --format csv                        # the table of the groups
```

The first table has one row per group with its sessions, how many of them have data, the peak memory, the CPU time and the number of samples; the rows are sorted by peak memory, those without data last. The second table lists the commands (program names only, never arguments) with the highest peak memory, with their sessions and CPU time. Memory is shown in KiB, MiB or GiB with its kind (`pss`, `rss`, or `mixed` when a value holds both), CPU time as a duration. An estimate carries a tilde (`~`): CPU time always, and every value that includes a sample tied to its session by directory and time.

- **`--top`** (default 25, 0 shows all) limits the rows of the tables and the commands of the report. JSON and CSV hold every group; `--format csv` holds the table of the groups only.
- **Filters.** `--source`, `--project` and `--session` select the sessions, as for every analysis. A period (`--since`, `--until`) counts each sample by its own time, so peak memory, CPU time and the number of samples are those of the samples taken in it. The report has the sessions with an event or a sample in the period; a sample is still tied to its session among all sessions.
- **No data** is shown as `n/a` (`null` in JSON, an empty cell in CSV), never as zero: the session did not run in a poimen terminal, ran on Windows (poimen takes no samples there), its samples were rotated away, or they could not be tied to it. When no selected session has data, also when there is no samples file, the command says that no resource data was found and exits with 0 (with `--format json` or `csv` it says so on standard error and prints the empty report).
- A peak is the largest sampled value, and commands come from the three largest processes of each sample only, so their CPU time and sessions are lower bounds.

## Timeline

The application (and the `timeline` tool of the MCP server) shows the context size of every request of one session, with its compactions, tool errors, failed hooks, permission prompts, model switches and agent calls. Every point carries the model of its request (the request's model, else the session's), and a model switch is a marker where two consecutive main-agent requests ran on different models. An agent call is a marker where the session delegated to an agent run (a subagent, a forked skill or a workflow run), one per run, with its type or name, its depth and its duration when the run has an end. There is no CLI command for it.

The list of sessions to choose from (also the MCP tool `sessions`) has every session with an event in the period (or that ends in it) that made a main-agent request at all, also one after the period. Its request count is that of the period and can be 0; start, end, peak context and files are those of the whole session, and `ended_in_period` says whether it ends in the period. The timeline of a session, and its call tree, are always complete.
