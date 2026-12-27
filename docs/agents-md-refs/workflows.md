# Workflows and dependencies

- Every action and reusable workflow in `.github/workflows/` from outside `GravionLabs/` is referenced by the full commit SHA of a release tag with the version as comment (`owner/action@<sha> # v1.2.3`).
- `GravionLabs/ci` is followed at the major tag `@v1`, never `@main` or a SHA: a new 1.x release is used by the next run, a breaking change becomes `v2` and is taken over deliberately.
- The `app` job of `app.yml` is the check required on `release/next`: it must run on every pull request and stay green when no app files changed.
- A push to `release/**` runs the app jobs only when the app changed (`scripts/app-changes.mjs`, the list of the pull requests) since the newest ancestor whose run of `app.yml` ended green, never since the commit before the push: a newer push cancels the older run, and its change would stay untested. After a red run every later push tests the app again until it is green. A push to `main` and a run by hand run everything.
- `ci.yml` excludes the app crate and needs no system libraries; keep it so.
