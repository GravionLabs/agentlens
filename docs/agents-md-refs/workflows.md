# Workflows and dependencies

- Every action and reusable workflow in `.github/workflows/` from outside `GravionLabs/` is referenced by the full commit SHA of a release tag with the version as comment (`owner/action@<sha> # v1.2.3`).
- `GravionLabs/ci` is followed at the major tag `@v1`, never `@main` or a SHA: a new 1.x release is used by the next run, a breaking change becomes `v2` and is taken over deliberately.
