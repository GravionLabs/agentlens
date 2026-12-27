# Releases

A push to `main` releases (`.github/workflows/release.yml`, which calls the shared workflow of `GravionLabs/ci`). Signing, secrets and rotation: [releasing.md](../releasing.md).

- Do not pin `next-version` in `GitVersion.yml`. The minor bump comes from the `chore: release minor` commit (`+semver: minor`) that the `github-release` skill adds when it finishes `release/next`.
- GitVersion bumps from the last tag, so the version is the next minor of the last release, not the number in the branch name (`release/0.12` was published as v0.11.0).
- Milestones are named after the version the release gets.
