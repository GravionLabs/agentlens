# Objectives

An `[Objective]` (label `objective`) is the level above the Epic, an outcome that spans several Epics or Features, also in other repositories of the same owner. It names the outcome, never the implementation. How an Objective becomes releases: [delivery model](https://gravionlabs.github.io/skills/delivery/model).

## Place

An Objective lives in the leading repository of its outcome, the one that carries most of the work ([ADR 0014](https://github.com/GravionLabs/skills/blob/main/docs/adr/0014-an-objective-lives-in-the-leading-repository-of-its-outcome.md)). One affected repository is private: the Objective lies in a private repository, and no public issue names it.

## Public and private

- A public issue can be a sub-issue of a private Objective. Readers without access see no parent on the public issue.
- A public issue can be blocked by a private one. Only readers with access to the blocker see the link.
- The token needs read access to the Objective's repository and to every target repository; `GH_TOKEN` of Actions sees only its own repository.

## Body

- `## Outcome`: what is true when it is done.
- `## Affected repos`: `<owner>/<repo>` list.
- `## Requires`: one line per prerequisite, see below.
- `## Acceptance Criteria`: a checklist a human verifies.
- Children are native sub-issues (Features or Epics, `sub-issues.md`), not a checklist. No implementation details.
- Planned with `planner <owner/repo#nr>`: Features in the target repositories, created and linked by `create-from-plan.md`.

## Requires

One of two forms:

`Requires: <owner>/<repo>@<milestone> released|rc`

`Requires: <owner>/<repo>#<feature>`

- `#<feature>`: the Feature is closed and the release that shipped its last PBI is tagged.
- `released`: the milestone is closed (`github-milestone close`).
- `rc` (the normal case): the `release-test` issue of the milestone carries the marker `<!-- release-test-rc -->`.
- Code dependencies between issues stay native `blocked-by` links, never `Requires`. Into another repository, `deliver` waits for the blocker to close as completed, nothing more; only a `Requires:` line waits for a release.
- A Feature left out on purpose gets the label `deferred`: it stays a child and contributes no work, so the Objective is only partly released (`deliver-loop --objective` ends `partly released` when only `deferred` Features are open).
- `deliver-loop --objective` starts a unit (the open Features of one repository's milestone) only once every `Requires:` of the Objective and of its Features holds; it reads them again every 60 s while the unit waits.
- An invalid `<owner>/<repo>` (not two segments of letters, digits, `.`, `_`, `-`, and neither `.` nor `..`; #574) is not used: the line is dropped, the other `Requires:` lines still count.

## Order

The order between Objectives is a native `blocked-by` link between two Objective issues, also across repositories of the owner. The gate `objective-next` of `deliver` (`references/gates.md`) lists the open Objectives of an owner as `ready`, `blocked` (open blockers), `waiting` (a `Requires:` line does not hold) or `done` (all children closed, waiting for the human to close it) and names the current one: the `ready` Objective of the repository of the call, else the oldest `ready` one.

## Closing

When all children are closed, a human checks the Acceptance Criteria and closes the Objective. No skill closes it.

## Milestones

An Objective never has a milestone (`milestones.md`, [ADR 0010](https://github.com/GravionLabs/skills/blob/main/docs/adr/0010-milestones-hold-features-as-a-roadmap-and-record-what-a-release-shipped.md)); `github-milestone assign` refuses it like an Epic.
