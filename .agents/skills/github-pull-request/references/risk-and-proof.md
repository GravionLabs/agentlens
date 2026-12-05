# Risk and visual proof

A reviewer of an agent-written pull request needs the risk and the visible result first. Both sections are always in the body of a normal PR. Release mode (`release-mode.md`) has neither.

## Risk

Input `risk`: `level` (low|medium|high), `what` could break and for whom, `backout` how to undo it. Body: `Level: <level>. <what>. Backout: <backout>.` Without the input: `Risk: not assessed`. The delivery gates read the level from the `Level: <level>.` line of this section (heading `## Risk`, outside code fences): without it a person merges.

| Level  | Changes                                                                                                                                                                                                    | Example                                                             |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| low    | docs, tests, an internal refactor with tests                                                                                                                                                               | Clarify the planner skill text                                      |
| medium | a behavior change inside one module, or an additive, backward-compatible change of a public interface                                                                                                      | Add an optional field to a protocol message that old clients ignore |
| high   | a breaking change of a public interface, a persisted format or a migration, authentication, authorization or security, deleting or overwriting user data, writing outside the repository, a protected path | Add a persisted file format in the vault: an old reader fails on it |

Backward-compatible: an old reader keeps working and no existing field, command or tool changes meaning. A new optional field, request, command or read-only tool that changes no existing behavior is `medium`; a change that breaks an old client is `high`. The same table is in `planner` `references/risk.md` ([ADR 0021](https://github.com/GravionLabs/skills/blob/main/docs/adr/0021-an-additive-backward-compatible-interface-change-is-medium-risk.md)).

When changes of several levels meet, the highest level wins.

## Floor from the issue

The issue (PBI or Bug) may carry its own `## Risk` with `Level: <level>.`, the level planning expected ([ADR 0020](https://github.com/GravionLabs/skills/blob/main/docs/adr/0020-a-pbi-carries-an-expected-risk-that-is-the-floor-of-its-pull-request.md)). It is the floor of this section:

- Write at least that level: the higher of the issue's level and the input `level`.
- A lower level needs one more line in the section: `Lowered: <why>`, a sentence of at least three words. Without it the gates take the level of the issue; the review tier takes the higher of the two either way.
- Never copy `Merge: lead.` from the issue into the pull request: it counts only in the issue.
- An issue without `## Risk`: nothing changes.

## Visual proof

For a UI or behavior change that a person can see. Lines of the input `visual_proof`:

- `before: <path or text>`
- `after: <path or text>`
- `N/A: <reason>` for a non-UI change, e.g. `N/A: no UI change, skill text only`

Without the input: `N/A: not stated`. Never invent a screenshot path.
