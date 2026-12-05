# Gate scripts

Every mechanical check of delivery is a script in `scripts/gates/` that every executor calls (ADR 0012). `result.mts` holds the contract: a script wraps its body in `gateMain(fn)` and returns `{result, reason, evidence}`; a wrong argument throws `UsageError`, any other error becomes `fail`; stdout holds only the one JSON line, diagnostics go to stderr. A TypeScript executor calls `runGate(script, args, {cwd, env})` or `readResult(stdout, exitCode)`. No JSON, an unknown word or a word that does not match the exit code counts as `fail`.

Workers share the executor's OS user and login (ADR 0013): a pull request comment is no approval, the `--verdict` of `merge-approved` is a verdict file of the executor's own review round, and the risk level is read from `## Risk`, never from a mark (ADR 0018).

## Result

| `result` | Exit | Meaning                                          | The executor                     |
| :------- | :--- | :----------------------------------------------- | :------------------------------- |
| `pass`   | 0    | the check holds                                  | goes on                          |
| `fail`   | 1    | the check failed                                 | sets the issue aside, attention  |
| `usage`  | 64   | wrong arguments or config                        | stops and reports, never retries |
| `retry`  | 75   | not yet: checks pending, not mergeable yet       | backs off, runs it again         |
| `owner`  | 77   | the owner decides: protected path, risk, release | hands over, never merges         |

## Scripts

| Script             | Input                                         | Words                                                                        | Who acts                 |
| :----------------- | :-------------------------------------------- | :--------------------------------------------------------------------------- | :----------------------- |
| `verify-verdict`   | `<file> <pr> [--head]`                        | `pass` approve at the reviewed head; `fail` changes, bad file, other head    | review step              |
| `guard`            | `<pr> [--head] [--merge-risk] [--paths-only]` | `owner` protected path, risk, unreadable; `pass`                             | leaf flow, merge         |
| `merge-approved`   | `<pr> <sha> --verdict <file>`                 | `pass` merged; `retry` checks pending; `owner`; `fail` closed, conflict, red | merge step               |
| `merge-base`       | `<issue> [--base]`                            | `pass` base in evidence; `usage`; `fail` unreadable                          | start                    |
| `merged-meanwhile` | `<workspace> --base --issue [--run]`          | `pass` with commits and files; `retry` fetch failed                          | before the implementer   |
| `stage`            | `get\|set <issue> <stage>`                    | `pass`; `retry` rate limit; `fail`                                           | loop (`agent:handover`)  |
| `app-token`        | `<owner>/<name> --out <file>`                 | `pass` token in file; `retry` 5xx; `fail` 401, 404; `usage`                  | loop, per repository     |
| `limits`           | `<run> <issue> <kind> [<step>]`               | `pass` below the limit; `owner` reached; `usage`                             | before a counted session |
| `release-gate`     | `<o/r> --milestone --base`                    | `retry` open, publishing; `fail`; `owner`; `pass`                            | release step             |
| `next-issue`       | `<issue\|milestone> [--trust-authors]`        | `pass` with `issue` or `null` and `waiting`; `usage`                         | frontier                 |
| `objective-plan`   | `<o>/<r>#<nr>`                                | `pass` plan; `usage`; `fail`                                                 | `--objective --dry-run`  |
| `objective-next`   | `[--owner] [--repo]`                          | `pass` `current`; `fail` none ready                                          | bare `--objective`       |

Details that matter for a caller:

- `verify-verdict`: evidence `findings`, `unmet` for `changes`; `reviewedHead`, `prHead` for another head.
- `guard`: the level is the `Level:` of `## Risk`, at least the issue's (`judgeRisk`); no known level is `owner` whatever `--merge-risk` says. `protectedPaths` and `mergeRisk` come from `.agents/config.json` at the merge base. A ready issue (#1427) is merged within its plan: level hands nothing over, a protected path its Technical Notes name passes, an unnamed one or `.github/workflows/` is `owner`; the pass carries `ready` and `raised`. The loop calls `guardCheck` in-process.
- `merge-approved`: one attempt, only of `<sha>`, no lock, no wait: call it under the merge lock and back off on `retry`. The verdict file must name `<sha>` as `head`. `--unreported-ok` accepts no reported checks once the executor waited. `owner` also for a base that changed since it was read; a push after the read is refused by the tracker. The loop calls `mergeApproved` in-process.
- `merge-base`: `--base`, else `main` for a Bug labeled `hotfix` (evidence `branch`, `backmerge`), else `deliver.base`, else `release/next`.
- `merged-meanwhile`: evidence `commits`, `files`, `file` (`<git-common-dir>/deliver/<run>/<issue>.merged-meanwhile.md`, never committed).
- `app-token`: settings `DELIVER_APP_ID` and `DELIVER_APP_KEY_FILE` or `DELIVER_APP_KEY_COMMAND`; the file has mode 0600, the token is never printed; `usage` for half-set settings or a file inside a checkout.
- `limits`: kind `fix` (2 per issue and run) or `retry` with a step (`implement`, `fix-<n>`, `review-<n>`; one per step); counts `step.started` events with `deliver.counted`.
- `release-gate`: first match; `evidence.retroDone` says whether the retro comment exists, run the retro only when `false`.
- `next-issue`: with `deliver.requireReady` only a leaf with a valid ready mark is ready, the others wait as `not ready`.
