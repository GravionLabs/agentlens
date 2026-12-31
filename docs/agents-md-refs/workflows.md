# Workflows and dependencies

- Every action and reusable workflow in `.github/workflows/` from outside `GravionLabs/` is referenced by the full commit SHA of a release tag with the version as comment (`owner/action@<sha> # v1.2.3`).
- `GravionLabs/ci` is followed at the major tag `@v1`, never `@main` or a SHA: a new 1.x release is used by the next run, a breaking change becomes `v2` and is taken over deliberately.
- The `app` job of `app.yml` is the check required on `release/next`: it must run on every pull request and stay green when no app files changed.
- The job `contrast` of `app.yml` (lint and the browser check) has no condition: it runs on every pull request and push.
- A push to `release/**` runs the app jobs only when the app changed (`scripts/app-changes.mjs`, the list of the pull requests) since the newest ancestor whose run of `app.yml` ended green, never since the commit before the push: a newer push cancels the older run, and its change would stay untested. After a red run every later push tests the app again until it is green. A push to `main` and a run by hand run everything.
- `ci.yml` excludes the app crate and needs no system libraries; keep it so.
- A pull request that changes Windows-only code runs clippy and the tests of the CLI crates on Windows (job `windows-code` of `app.yml`, reported by `app`). The rule is in `scripts/app-changes.mjs`, nowhere else.

- **Release age of Helix.** `pnpm-workspace.yaml` exempts `@gravionlabs/helix-*` from `minimumReleaseAge` (ADR 0007, amendment #718). That exemption must match the `minimumReleaseAge: null` rule for `@gravionlabs/helix-*` in the shared preset `github>GravionLabs/ci`, so pnpm accepts every version Renovate raises. Other scopes keep the 7-day minimum.
