# Definition of ready per level

`refine <nr>` checks the issue against the list of its level. A point is met when the body (or, for children, the sub-issues) states it concretely; only the missing points go to `grill-me`. Facts the code answers are looked up, not asked.

with `governance`: also `references/governance.md`

Milestone points follow [ADR 0010](https://github.com/GravionLabs/skills/blob/main/docs/adr/0010-milestones-hold-features-as-a-roadmap-and-record-what-a-release-shipped.md) (`github-issue` `references/milestones.md`).

## Objective

`refine <owner/repo#nr>` of an `[Objective]` (`github-issue` `references/objectives.md`); the children are read across the affected repositories.

- Outcome present (`## Outcome`).
- Every repository of `## Affected repos` has at least one child (Feature or Epic) as sub-issue.
- Acceptance criteria present as a checklist a human verifies.
- No implementation details in the body.
- Every child issue that pulls in a pin (`SOURCE.txt`, a tag in a dependency) has a `Requires: <owner>/<repo>#<feature>` or `Requires: <owner>/<repo>@<milestone> released|rc` edge, in the child or in the Objective's `## Requires` (a code dependency stays a native `blocked-by` link). A pin without an edge is a gap.
- No milestone on the Objective.

## Epic

- Outcome: what is true when the Epic is done.
- Scope and out of scope.
- Features as sub-issues.

## Feature

- Goal.
- Acceptance criteria, testable.
- PBIs as sub-issues with blocked-by links.
- Milestone: the release it is planned for, or none.

## PBI

- No milestone (set at merge).
- Testable acceptance criteria.
- `## Current behavior` and `## Desired behavior`, stated as behavior (not as steps).
- Files and symbols named, never line numbers (the body must stay valid while the code moves).
- Where the tests go: a `Tests: <seam>` line naming the public interface.
- `## Out of scope`.
- Size S or M (size L: split, see `## Refine` in `SKILL.md`).
- A `## Risk` section with `Level: low|medium|high.` and a reason (`risk.md`); without it the item is not ready, and `refine --check` reports it as a question.
- A `Tier: <tier> — <reason>` line (`refine` adds a missing one, `SKILL.md` `## Refine`).
- `## Protected paths` passes.

## Bug

All PBI points (no milestone included), plus repro steps or a failing test to write first.

## Protected paths

The check is mechanical: `<skill-dir>/scripts/check-protected.mts` matches the files of each item with `deliver.protectedPaths` of the repository, else `protected-paths.json` of the `deliver` skill (`slicing.md`, "Protected paths").

```powershell
node <skill-dir>/scripts/check-protected.mts --plan <plan.json> --root <repository> [--fix]
```

- Plan: write the plan to a temporary file outside the repository and pass it.
- `refine`: there is no plan; write `{"items":[{"id":"#<nr>","body":"<body>","files":[…],"labels":[…]}]}` with the files the body names and the exploration finds, and the labels of the issue.
- Exit 1 (`error:`): Technical Notes that do not name the protected file, or an item that changes `.github/workflows/` together with other files. The item is not ready and is not created. `--fix` names the files; split a workflow change into its own PBI per `slicing.md` and write the body to the plan or issue. A protected path needs no label. `refine --check` never writes: the error makes `ready` false and becomes a question.
- A manifest whose change is dependencies only passes when the Technical Notes carry the line `Dependency-only: <path>, …` (paths as in `files`). Write it only when no other key of the manifest changes.
- `warning:` (no files listed): look the files up and list them; report it when it stays.

## Milestone

`refine M<nnn>`: read the open PBIs and Bugs of the milestone (`github-milestone` `Get-Milestones.ps1 -Mode issues`). Per item without a `Tier:` line add `Tier: <tier> — <reason>` (tier table of `plan-schema.md`; without a clear match the size fallback: S fast, M standard, L strong), then report `#<nr> Tier: <tier> — <reason>` for each changed item and `unchanged` for the rest.

## Ready mark

A PBI or Bug that passes its list, has no open decision and was accepted by the owner gets the mark (#1370): the label `ready` and one marker comment.

- Marker comment: `<!-- ready: sha256=<hash> -->`, then one line (date, "accepted by the owner"). `<hash>` is the SHA-256 of the issue body as it stands after the refinement, so it covers `## Risk` and the merge marker: any edit, also of the accepted risk, voids the mark.
- `node <skill-dir>/scripts/ready-mark.mts hash|set|verify <nr>` (the hash is never computed by the model). `set` adds the label, removes `needs-refinement` and `needs-decision`, and writes the comment, or edits the one it finds; an unchanged issue is left as it is (one comment, not two). `verify` is a gate (`pass`, or `fail` with the `reason`): the label is present and the hash of the current body equals the marker of an owner, member or collaborator.
- Who may set it: `refine`, only after the owner's answer (`## Ready summary`), or the owner by hand. A label without a matching marker counts as not ready.
- A check that fails (`refine`) removes `ready`, deletes nothing else and reports the gaps. `refine --check` is read-only: it reports `ready: true|false`.
- Not marked: Objectives, Epics, Features. Nothing reads the mark yet (executors are out of scope).

## Ready summary

`ready` is set by the owner's answer, never by `refine` alone: the answer is the acceptance of scope, decisions and risks ([ADR 0022](https://github.com/GravionLabs/skills/blob/main/docs/adr/0022-ready-is-the-acceptance-and-the-loop-merges-what-stays-within-the-ready-issue.md)).

- Scope: `refine` of a Feature, an Epic or a milestone checks every open leaf (PBI, Bug) as before, then shows **one summary**; `refine <nr>` of a single PBI or Bug shows the same summary for that one leaf.
- Per leaf that passes: id, title, `Level:` with the cause sentence of its `## Risk`, and the protected paths its Technical notes name. A leaf that touches `.github/workflows/` carries the note "the merge goes to you".
- Leaves that fail are listed below with their gaps and get no `ready`.
- One question: **all**, **these** (a list of ids) or **none**. `ready-mark.mts set <nr>` runs for the chosen leaves only; none sets nothing. Run it after the last body edit, since any edit voids the mark.
- No answer, no mark: the non-interactive mode (a workflow subagent) returns the summary as one `questions[]` entry (options `all`, `these`, `none`; recommended `none`; `blocks` the leaf ids) and writes no label and no marker.
