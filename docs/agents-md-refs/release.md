# Releases

Signing, secrets and rotation: [releasing.md](../releasing.md).

- Do not pin `next-version` in `GitVersion.yml`.
- GitVersion bumps from the last tag, so the version is the next minor of the last release, not the number in the branch name.
- Milestones are named after the version the release gets.
