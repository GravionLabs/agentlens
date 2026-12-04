# Loop

`node <skill-dir>/scripts/deliver-loop.mts <selection>` runs `/deliver` once per ready issue in a fresh session, has each pull request reviewed by `deliver-review`, merges it after an `approve` and closes the issue. Gates: [gates.md](gates.md). Host verbs: [host-verbs.md](../../host-poimen/references/host-verbs.md). Sessions of an orchestrator: [orchestration.md](orchestration.md).

## Flags and settings

One selection, else exit 64 (`--clean` needs none). A flag wins over the `deliver` key of `.agents/config.json`. The parser in `deliver-loop.mts` is the list; a test compares both.

| Flag                         | Key               | Default                | Meaning                                       |
| :--------------------------- | :---------------- | :--------------------- | :-------------------------------------------- |
| `--milestone <M>`            |                   |                        | open PBIs, Bugs of M; `next`: all in order    |
| `--feature <nr>`             |                   |                        | open PBIs, Bugs below the Feature             |
| `--issues <nr,…>`            |                   |                        | those issues                                  |
| `--objective [<o>/<r>#<nr>]` |                   | bare: `objective-next` | an Objective across repositories              |
| `--base`                     | `base`            | `release/next`¹        | base branch                                   |
| `--tracker`                  | `tracker`         | `github`               | `scripts/tracker/<name>.mts`                  |
| `--harness`                  | `harness`         | `claude`               | `claude` or `copilot`                         |
| `--max`                      |                   | 0 (no cap)             | most issues of the run                        |
| `--parallel`                 | `parallel`        | 3                      | sessions at once per repository and base      |
| `--max-sessions`             | `maxSessions`     | 3                      | cap across the repositories of an Objective   |
| `--model`, `--review-model`  |                   |                        | refused (exit 64): set `models`               |
| `--merge-risk`               | `mergeRisk`       | `medium`               | highest risk merged; the flag is refused      |
| `--review-harness`           | `review`          | the implementer's      | `{ model, harness, effort, issueNote }`       |
| `--session-minutes`          |                   | 90                     | one session (below 60 with an app token)      |
| `--merge-minutes`            |                   | 30                     | wait for checks, then `checks did not finish` |
| `--handover-minutes`         | `handoverMinutes` | 120                    | wait for handed-over PRs; 0: exit 3 at once   |
| `--wait-minutes`             | `waitMinutes`     | 120                    | wait for blockers; 0: exit 2 at once          |
| `--dry-run`                  |                   |                        | print the order, start nothing                |
| `--clean`                    |                   |                        | remove worktrees of earlier runs              |
| `--ignore-blockers`          |                   |                        | ignore `blocked-by` and `Requires:`           |
| `--allow-no-required-checks` |                   |                        | accept a base without required checks         |
| `--trust-authors`            |                   |                        | issues of authors without write access        |
| `--no-retro`                 | `retro`           | off                    | `{ enabled, model }`                          |
|                              | `requireReady`    | `false`                | only a valid ready mark starts                |
|                              | `protectedPaths`  | see below              | a hit is handed over                          |
|                              | `workerEnv`       |                        | env of workers; `DELIVER_*` refused           |

¹ `release/next` for `--milestone` and `--feature`, else the default branch.

- `review.issueNote` (default `false`) writes the review summary on the issue too. `review.model` defaults to the role `review`.
- `protectedPaths` default: `.github/`, `.claude/`, the config directory, package manifests; a manifest that changes only dependencies is no hit (rules in `protected-paths.mts`). `mergeRisk` and `protectedPaths` are read from the config at the merge base.
- `localFullSuite` (default `false`) is read by `/deliver`: `true` runs the full suite before the pull request.
- Unknown `deliver` keys are ignored with a warning; `DELIVER_MIN_*` is read as `DELIVER_*` with a warning.
- Rust: `workerEnv: { "RUSTC_WRAPPER": "sccache" }`, never a shared `CARGO_TARGET_DIR`.

## Flow

`leafStep` (`scripts/leaf.mts`, [leaf driver](orchestration.md#leaf-driver)) delivers each issue in every mode. Each call reads the events and the tracker and returns one action: `start-worker`, `wait-any` or `end`. By hand: `step.mts leaf <nr> --run <run>`. `--report` writes `report.md` (flow and cost).

```mermaid
stateDiagram-v2
  [*] --> implement: start, no open pull request
  [*] --> review: start, open pull request
  [*] --> merged: start, merged pull request
  implement --> review: pull request open
  review --> fix: changes (fix round left)
  fix --> review: pull request pushed
  review --> merge: approve, guard pass
  merge --> fix: conflict, or a check red on the pull request and not on the base (fix round left)
  merge --> merged: merge-approved pass
  implement --> ended: question, failure, refused start
  fix --> ended: question, failure, refused start
  review --> ended: third fix round, failure, guard, refused start
  merge --> ended: third fix round, failure, guard
  merged --> [*]
  ended --> [*]: class
```

- Start: the tracker alone decides (ADR 0016), whatever the label.
- Review: fresh worktree at the head, `--no-comment`; the flow posts the text. No review for a pull request the guard hands over.
- `approve`: only the reviewed commit is merged; a later push hands over. A red check: failed jobs rerun once, then a fix round.
- `changes`: fix round with `--review-file`; at most 2 per issue and run (a merge conflict counts), a third sets aside as `needs-decision`.
- A worker without result gets one second try per step; `blocked` hands over with its question. A harness failure (exit ≠ 0, no `result:`) waits 5, 15, 60 minutes; the fourth in a row ends the run (exit 5).
- After its own merge the flow closes the issue. Several open pull requests: none merged, hand over.

An end without a merge has a `class`, the start of the hand-over comment: `owner-merges`, `owner-decides`, `failed`, `refused` (no comment).

## Risk and labels

- Level: `Level:` of `## Risk` of the pull request, at least the issue's (ADR 0020; lower needs `Lowered: <why>`). None: `high`.
- Above `mergeRisk`: handed over; `Merge: lead.` with `Level: high.` in the issue lets the loop merge it.
- Ready issue: merged within its plan (#1427); a level above the issue's adds `risk-raised`.
- Review tier: role `review`; `risk` uses `models.reviewByRisk`; `strong` over the floor (protected path, 400 lines, 15 files, 40,000 characters); `low` on `fast` is a light review.
- Only the loop writes `agent:handover` (ADR 0017). A mark never authorizes a merge (ADR 0013).
- Comments are written once, first line a marker (`<!-- deliver-handover: <reason> <sha> -->`).

## Models

Key `models`: `tiers.<harness>.<fast|standard|strong>`, `roles.<role>`, `effort.<tier>`. Roles: orchestrator, triage, planner, implement, review, retro, release. The implementer tier is the issue's `Tier:` line, else `standard`. `scripts/resolve-model.mts <role> [--tier] [--risk] [--harness] [--json]` prints the model. `results.jsonl` has `model`, `tier`, `effort`, `risk`, `reviews`, `phases` per issue.

## Objective run

`--objective <o>/<r>#<nr>` works one frontier over the repositories, each in its own clone (`scripts/objective-run.mts`). A unit is the milestone of open, not `deferred` Features; it starts when its `Requires:` hold (polled every 60 s). Each attention case goes once to `deliver-triage`. `--dry-run` prints the plan. Run folder `<events dir>/deliver/<run>/<owner>/<repo>/`; its `stop` file stops the run. The last line `partly released` (exit 0): only `deferred` Features are open.

Blockers: an open `blocked-by` or an unmet `Requires:` holds an issue.

## Retro and release

With `--milestone`, once nothing is open: `/retro --milestone <M> --post` (`deliver.retro.enabled`, default `false`; `deliver.retro.model`; `--no-retro`; once per release), then the release pull request into the default branch, never merged, with `Retro: <url>`. An open `release-test` issue never starts. A missing `release/next` is cut.

## Waiting and ends

- Handed-over pull requests: polled every 60 s up to `handoverMinutes`; a conflict gets one repair.
- Blockers: polled every 60 s up to `waitMinutes`.
- Red base: rerun once, else `[Bug] fix: <base> is red` is delivered first; at most 2 per run.
- Rate limit: wait and repeat, at most 3 in a row.
- Token: `DELIVER_SESSION_TOKEN` or the App (`DELIVER_APP_ID`, `DELIVER_APP_KEY_FILE` or `DELIVER_APP_KEY_COMMAND`); the merge uses your login.
- Stop: Ctrl-C or the `stop` file; run again to resume. Worktrees are removed after a merge (`scripts/worktrees.mts`); `taskkill /T` ends a session on Windows.

| Exit | Meaning                        |
| :--- | :----------------------------- |
| 0    | `done`                         |
| 2    | `blocked`                      |
| 3    | `waiting for a handed-over PR` |
| 5    | `failed` (harness)             |
| 130  | stopped                        |

## Output and events

Log `<git-common-dir>/deliver/loop.log`; OSC 7501 (ADR 0007; `DELIVER_PROGRAM_STATUS=0` off); agent-events (`<run>.jsonl`, `AGENT_EVENTS_DIR`). Event contract: profile `deliver@2`, fields under `deliver`, `reason` and `text` of handover and aside at the top level, reason codes prefixed `deliver.` (`reasonCode` in `events.mts`). Fields are only added within `v` 1.

| `type`                            | Fields under `deliver`                       |
| :-------------------------------- | :------------------------------------------- |
| `deliver.merged`                  | `repo`, `issue`, `pr`, `risk`, `raised`      |
| `deliver.handover`                | `repo`, `issue`, `pr`                        |
| `deliver.aside`                   | `repo`, `issue`, `pr`, `hold`                |
| `deliver.gate`                    | `repo`, `issue`, `gate`, `result`            |
| `deliver.sessions`                | `repo`, `running`, `limit`                   |
| `deliver.milestone.done`          | `repo`, `milestone`, `merged`, `aside`, `pr` |
| `deliver.triage.started`, `.done` | `repo`, `case`, `issue`, `action`            |

`ci.publish.ok` and `ci.publish.failed` come from `Get-PublishState.ps1 -Events`.
