# Expected risk of a PBI

Every PBI and Bug the planner creates carries a `## Risk` section ([ADR 0020](https://github.com/GravionLabs/skills/blob/main/docs/adr/0020-a-pbi-carries-an-expected-risk-that-is-the-floor-of-its-pull-request.md)). Its level is the floor of the `## Risk` of the pull request: `deliver` states at least that level, the guard, the merge gate and the review tier read both.

```markdown
## Risk

Level: high. Adds a persisted file format in the vault: an old reader fails on it.
```

## Assess

Ask what could break, and for whom. Levels as in `github-pull-request` `references/risk-and-proof.md`:

| Level  | Changes                                                                                                                                                                                                    | Example                                                             |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| low    | docs, tests, an internal refactor with tests                                                                                                                                                               | Clarify the planner skill text                                      |
| medium | a behavior change inside one module, or an additive, backward-compatible change of a public interface                                                                                                      | Add an optional field to a protocol message that old clients ignore |
| high   | a breaking change of a public interface, a persisted format or a migration, authentication, authorization or security, deleting or overwriting user data, writing outside the repository, a protected path | Add a persisted file format in the vault: an old reader fails on it |

- Backward-compatible: an old reader keeps working and no existing field, command or tool changes meaning. A new optional field, request, command or read-only tool that changes no existing behavior is `medium`; a change that breaks an old client is `high`.
- Several levels meet: the highest wins.
- The same table is in `github-pull-request` `references/risk-and-proof.md`; the rule is [ADR 0021](https://github.com/GravionLabs/skills/blob/main/docs/adr/0021-an-additive-backward-compatible-interface-change-is-medium-risk.md), an amendment of [ADR 0020](https://github.com/GravionLabs/skills/blob/main/docs/adr/0020-a-pbi-carries-an-expected-risk-that-is-the-floor-of-its-pull-request.md).
- Name the cause in one sentence (the format, the migration, the permission), not the level alone.
- `Level: <level>.` is one of the three words, outside a code fence; the line the gates read.

## Accepted high risk

The owner accepts a risk with the answer that sets `ready` (`ready.md`, `## Ready summary`, [ADR 0022](https://github.com/GravionLabs/skills/blob/main/docs/adr/0022-ready-is-the-acceptance-and-the-loop-merges-what-stays-within-the-ready-issue.md)): the summary shows the cause sentence of `## Risk` per leaf. `Merge: lead.` is superseded for a ready issue; an issue without a valid ready mark keeps the rule of ADR 0020: a high risk is handed to a person at the merge, and a line `Merge: lead.` is a decision of a person, never added on your own.
