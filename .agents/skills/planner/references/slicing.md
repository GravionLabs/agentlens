# Slicing rules

Adapted from `to-tickets` in [mattpocock/skills](https://github.com/mattpocock/skills) (MIT License, Matt Pocock). Reworded for this hub.

## Vertical slices

- Each item delivers one thin end-to-end behavior and is verifiable alone: a test, command or visible result proves it without the other items.
- Each item fits one fresh session: a reader can finish it from its body without re-exploring. Too big for that → split; too small to verify alone → merge.
- Slice by behavior, not by layer. "Add column", "add endpoint", "add UI" as three items is a horizontal split; one item per user-visible behavior is the target.
- Order by risk and dependency: unknowns and shared foundations first, each `blocked_by` only what it truly needs, so independent items can run in parallel.

## Cross-repository prerequisites

A native `blocked-by` is enough when another repository's issue only has to be done: it holds once the blocker is closed as completed. Write a `Requires: <owner>/<repo>@M<n> released|rc` or `Requires: <owner>/<repo>#<feature>` line only when the work consumes a published release of another repository (a crate, a package, a pinned binary).

## Test seams

Adapted from `tdd` and `to-spec` in [mattpocock/skills](https://github.com/mattpocock/skills) (MIT License, Matt Pocock). Reworded for this hub.

Per item the plan names the public interface its tests go through (`items[].seam`, body line `Tests: <seam>`).

- Existing seam first: reuse an interface that already has tests (find them in the exploration).
- Highest seam possible: the command, endpoint or public function a caller uses, not a helper below it.
- Few seams: ideally one per item; every extra seam is a reason to look again.
- A new seam is one with no existing test at that interface and not obvious from the code. It becomes a question in `questions[]` (`questions.md`): the options are the new seam and the existing one, the existing one is `recommended`, `blocks` lists the item.

## Wide refactors

A change touching many call sites is never one item. Plan it as:

1. **Expand**: add the new API or shape next to the old one; everything still passes.
2. **Migrate**: batches of call sites, each batch one item (`blocked_by` the expand item), each green on its own.
3. **Contract**: remove the old API once the last batch landed (`blocked_by` every migrate batch).

## Sizing

| Size | Meaning                                                        |
| :--- | :------------------------------------------------------------- |
| S    | a few files, one concern, minutes of work                      |
| M    | one module or component with its tests, one session            |
| L    | at the edge of one session; split it unless it cannot be split |

## Skill installer files

A PBI that installs, updates or syncs skills (`skills-manage`, `npx skills add` or `update`) also changes what the installer writes. List these in its `files`, or they stay stale:

- `skills-lock.json`
- `.claude/skills/<name>` (the link, a copy on Windows) and `.agents/skills/<name>/` per installed or removed skill; `.claude/skills/*` when the names are not known yet

Leave out a path the repository ignores (`git check-ignore <path>`): it is local install state and in no pull request.

## Protected paths

`deliver-loop.mts` never merges a pull request that changes a protected path; a person merges it. A protected path is no reason for the label `interactive`: the item names the file and is delivered like any other.

1. Read the list: `deliver.protectedPaths` of `.agents/config.json` (it replaces the default), else the default list in `protected-paths.json` of the `deliver` skill (`.claude/skills/deliver/`, `~/.claude/skills/deliver/`, `.agents/skills/deliver/`; in this repository `skills/delivery/deliver/`). `dir/` is a directory at the root, anything else a file name anywhere, compared without regard to case. A package.json that only gains or changes entries of its dependency maps (`dependencies`, `devDependencies`, `peerDependencies`, `optionalDependencies`) is not a hit, so adding a dependency is ordinary work; a change to `scripts`, `packageManager`, `engines` or any other key is.
2. List in `files` every file the item will probably change (a CI workflow, an agent setting, a manifest, …) and run `scripts/check-protected.mts` (`ready.md`, "Protected paths"): it finds the hits and, with `--fix`, names them in the Technical Notes. A manifest change of dependencies only is declared with `Dependency-only: <path>` in the Technical Notes.
3. Name every protected file in the Technical Notes of the item (`Protected paths (a person merges): `<path>``); without the name the item is not ready. No label is added.
4. A change under `.github/workflows/` is still cut into its own PBI, as small as possible: only the workflow files, nothing else, because its merge goes to the owner. It gets no `interactive` label.
5. A following item gets that PBI in `blocked_by` only when it needs the change; otherwise it stays independent.

## The label `interactive`

The label `interactive` marks work that needs a person while it is done: a portal or store, secrets, a device test. The loop skips it; deliver it in a session: `/deliver <nr>`. The plan names these PBIs (ids and titles) in the summary and the reply.
