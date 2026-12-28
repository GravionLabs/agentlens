# AGENTS.md

Guidance for humans and coding agents working in this repository. Generated text (docs, issues, commits, code) is written in US English.

AgentLens reads the session files of coding agents: client files ─► adapter ─► normalized events ─► analyzer ─► report ─► CLI, MCP server and desktop application.

## Commands

Run what covers your change; CI runs the rest. A pull request that changes Windows-only code (a Rust file or `Cargo.toml` with a condition on `windows`) is also checked on Windows; the rule is in `scripts/app-changes.mjs`.

```sh
cargo fmt --all --check
cargo clippy --workspace --exclude agentlens-app --all-targets -- -D warnings
cargo test --workspace --exclude agentlens-app
```

For the application: `pnpm lint && pnpm format:check && pnpm test && pnpm build` and `cargo test -p agentlens-app`. Run `scripts/stage-sidecars.sh` (`.ps1` on Windows) once before `cargo test -p agentlens-app` or `pnpm tauri build`: tauri-build needs the staged `externalBin` files in `src-tauri/binaries`.

Integration tests are one binary per crate: a new test is a module in `tests/it/main.rs`, not a new file directly under `tests/`; run one topic with `cargo test --test it <module>::`. A test starts a binary through the crate's `tests/it/process.rs`.

## Rules

- **Layers:** logic belongs in `agentlens-core`, which has no UI or terminal dependencies; the CLI only parses arguments and formats output, and `src-tauri` only wraps `agentlens-core::api`.
- **Adapters and analyzers:** an adapter knows its client's file format and nothing else, and takes its root paths from an `Env` value, never from the real home directory. An analyzer consumes normalized events and the skill inventory, never raw client data.
- **Measured vs. estimated:** every token or cost value carries a `measured` flag. Values read from client data are measured; anything computed from file sizes or heuristics is estimated and is shown as such (a tilde; missing data is `n/a`).
- **Stable output:** what the analyses print (CLI JSON, MCP results, application commands) is a contract.
- **Fail soft:** the client formats are partly undocumented. A malformed or unknown record produces a warning and is skipped; it never aborts a scan or panics.
- **Read-only:** adapters never write to client data, and SQLite files are opened read-only. There are two exceptions, both opt-in and undoable: `agentlens mcp-setup --write` (ADR 0004) registers the MCP server in a client's configuration and makes a backup; the application's *Install command line tools* action (ADR 0006) writes only `~/.local/bin/agentlens` and `~/.local/bin/agentlens-mcp`, never overwrites a file it did not create, and *Remove command line tools* undoes it. On Windows the same action edits only the `bin_dir` entry of the user `PATH` (`HKCU\Environment\Path`), after a backup, and the installer removes it on uninstall (ADR 0008).
- **Timestamps** are `jiff::Timestamp` (UTC instants) everywhere in the model.
- **Privacy:** tests and fixtures use synthetic data only (no real prompts, file contents, paths of real projects or secrets).

## Branches and decisions

- Cut a branch from `release/next` and target it with the pull request; `main` only receives a finished `release/next`. One branch and pull request per PBI, with `Closes #<PBI>` and the task numbers in the body.
- A decision gets the `needs-decision` label: write the ADR in `docs/adr/` with the next free number and Status: Proposed, then wait for the owner.
- The order of work and the releases are the [milestones](https://github.com/GravionLabs/agentlens/milestones), not a file in the repository.

## Read before

- Before changing `src/` or `src-tauri/`, read `docs/agents-md-refs/application.md`.
- Before changing anything an analysis prints (report types, JSON, snapshots), read `docs/agents-md-refs/output-contract.md`.
- Before changing lint or format configuration, suppressing a finding or raising a lint tool, read `docs/agents-md-refs/lint.md`.
- Before changing `.github/` or a dependency version, read `docs/agents-md-refs/workflows.md`.
- Before changing the release build, `GitVersion.yml` or a version number, or before a release, read `docs/agents-md-refs/release.md`.
- Before changing `docs/` or `site/`, read `docs/agents-md-refs/docs-site.md`.
- Before changing `raycast/`, read `docs/adr/0010-raycast-extension.md`.

## Adding a rule

A new rule must be non-obvious, repeatedly encountered, specific enough to act on and not enforceable by a formatter, linter, test or other check (that becomes the check). Agents do not add it here: write it under "Suggested AGENTS.md additions" in the pull request; a person decides. Never write the state of work here or in a reference file. CI fails when this file or a reference file has more than 8,000 characters, or a reference file is not named here.
