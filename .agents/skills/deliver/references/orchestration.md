# Models of the sessions an orchestrator starts

An orchestrator is a session that starts other sessions: subagents, poimen panes, loops. A subagent or pane started without a model inherits the orchestrator's model. So before every start it resolves the model of the role and passes it.

The leaf flow and a poimen session that splits work start workers through the verbs of [host-verbs.md](../../host-poimen/references/host-verbs.md).

## Resolve, then pass

```powershell
node <deliver-skill-dir>/scripts/resolve-model.mts <role> [--tier <fast|standard|strong>] [--harness <claude|copilot>]
```

- Run it in the checkout of the repository the session will work in: its `.agents/config.json` wins over `~/.agents/config.json`.
- `--harness` is the one of the new session (default `claude`).
- The output is the model. Claude Code agent call: pass it as `model`. poimen `start_agent`: pass it as `model`.
- The loop (`deliver-loop.mts`) resolves the model of its own sessions. Pass `--model` or `--review-model` only to override the config.
- Effort: for the role `implement`, `--json` also gives `effort` (`models.effort.<tier>`, default `low` for `fast` only; absent: the harness default). Pass it with the model where the start takes one (`claude --effort`, `copilot --reasoning-effort`), else ignore it. No other role has one here (the review: `deliver.review.effort`).
- Exit 64 (wrong role, tier or config): fix the cause. Do not start the session without a model.

## Roles of the orchestrator's own starts

| Start                      | Role        | Tier                                   |
| :------------------------- | :---------- | :------------------------------------- |
| Interactive PBI            | `implement` | the `Tier:` line of the PBI (`--tier`) |
| Independent review of a PR | `review`    | of the risk                            |
| Release                    | `release`   | of the role                            |
| Planner pane               | `planner`   | of the role                            |
| Docs change                | `implement` | `--tier fast`                          |

A PBI without a `Tier:` line: no `--tier` (`standard`). "Of the role": no `--tier`, the config decides.

"Of the risk": no `--tier`, and `--risk <level>` with the level of `## Risk` of the pull request. Without `--risk` the review runs `strong`. Pass `--risk` only for a diff you read that changes no protected path, at most 400 lines, 15 files and 40,000 characters in added lines, with no binary or unshown file; else omit it (the risk floor of the loop).

`deliver-loop --objective` uses the same resolver for the sessions it starts.

## Start an Objective run

`deliver-loop --objective <owner>/<repo>#<nr>` starts the run itself: no orchestrator agent has to stay open, and it resolves the models of its sessions. Start it again to resume. Use the template below only for an orchestrator you run by hand (a subagent, a poimen pane) that works the Objective around the loop.

## Start prompt template of a hand-run orchestrator

Drawn from the orchestrated run of GravionLabs/helix#1204. Fill the `<…>` parts and give it to the orchestrator session.

```text
Orchestrate the run of the Objective <owner>/<repo>#<nr>.

Scope: <repositories>. Not in this run: <issues>.
Order: waves; a repository starts after the releases it requires. A native `blocked-by` into another repository holds until the blocker is closed as completed; only a `Requires:` line waits for a release. Re-read each milestone before its release.
Work: deliver-loop per milestone; interactive PBIs, reviews, releases and planning in sessions you start.
Log: one comment on the Objective, first line <!-- objective-run: <repo>#<nr> -->, edited after each step:
waves with status, log, "Needs the owner".
Authorization: <what the owner allows, for example: merge an interactive PR after an independent review with
green checks>. Release PR merges, protected paths, risk high and decisions between options go to the owner.

Models: never let a session inherit your model. Before each start, run
node <deliver-skill-dir>/scripts/resolve-model.mts <role> [--tier <t>] [--harness <h>]
in the checkout of that repository and pass the output as `model` (agent call, poimen start_agent).
- interactive PBI: implement --tier <Tier: line of the PBI; none: omit --tier>
- independent review: review --risk <risk level of the PR> (omit --risk for a protected path, more than 400
  changed lines, 15 files or 40,000 added characters, a binary file or an unread diff)
- release: release
- planner pane: planner
- docs: implement --tier fast
Start deliver-loop without --model and --review-model unless you mean to override the config.
```

## Leaf driver

The loop delivers each PBI or Bug through the leaf flow of `scripts/leaf.mts` (`leafStep`, imported in-process; [loop.md](loop.md), `## Leaf flow`), in an Objective run too. `--model`, `--review-model` and `--merge-risk` end the run with exit 64 (`usage`) before a session starts: the leaf flow takes the models from the config layers and its gates read `deliver.mergeRisk` at the merge base. In an Objective run the driver gives the leaf flow a view of the shared events (its repository only, task ids unqualified), names the repository to the tracker and the gates, and reads the model layers of the checkout of the run.

The driver (`scripts/leaf-driver.mts`) only asks for the next action and executes it:

```text
result = none
repeat:
  action = leafStep({tracker, events, issue, run, result})
  start-worker  -> start a harness session (HARNESSES) in the issue's worktree, keep the handle
  wait-any      -> await the first session that ends (with its result line and report path), or the timeout
  end           -> return the report as the issue's result
```

The loop passes `--session-minutes` to `leafStep` as the session budget of each worker (`sessionSeconds`, default 90 minutes). A session that reaches it counts as a session timeout: one more session of that step, the second one hands the issue over with `session timeout`.

The driver never decides, retries, skips or reorders an action and never calls a gate: it passes every outcome back unchanged as `result`. Stage labels, events, gates, limits, hand-over and merge happen inside `leafStep`, and so does the repair of a conflict at the merge: a fix round on the pull request branch (limits `fix`) whose brief says to merge the base, then a review of the new head before the merge; while fix rounds are left, a conflict that stays gets the next one. A pull request of an earlier run that changes a protected path differs: `leafStep` starts no session on it (a repair checks out its branch, protected paths too) and hands it over at once; the repair of handed-over pull requests at the end of the run then runs its one repair session (#1229).

The two verbs map to child processes in `scripts/process-host.mts` (wake kind `block`):

- `start-worker`: a harness session (`harness.mts`, the review harness for the reviewer) with the command of the brief, the issue file and the file variable of the start; the implementer works in `<repo>-wt-<nr>`, the reviewer in a fresh `<repo>-wt-<nr>-review` detached at the reviewed commit. Each session takes a slot. The handle is the session id of the run folder (`<handle>.jsonl` holds its output).
- `wait-any`: a call that returns when the first of the sessions ends (`done` with a `result:` line, else `error`), or `timeout`; without handles a plain wait. With `done` it carries the `report`: the path of a file with the result line, the exit code and the log path. A session ended at `--session-minutes` is `error` with `timedOut`. `blocked` never occurs.

What stays in the loop around the driver: the frontier (`next-issue`), the stop request (the sessions end, the task finishes `cancelled`), `deliver.parallel` and the slots, the rate-limit waits, the harness failures (a session that exits non-zero without a result line, not ended by the session timeout: a wait of 5, 15, then 60 minutes before its outcome reaches the leaf flow as `error` with `failure: "harness"`, which gives the step its one second try; a second end of that step without a result hands the issue over; the fourth harness failure in a row, counted across issues, ends the run with exit 5), the base check, the progress output, `results.jsonl`, the summary and the wait for handed-over pull requests. Steps of the repository run one at a time under its merge lock, so the run file has one writer at a time and merges stay one at a time. The first step of an item is its start, which reads the tracker (ADR 0016): a leaf left by `step.mts` or by an earlier run goes on from its pull request, whatever its label.
