# AGENTS.md

Generated text (docs, issues, commits, code) is written in US English.

AgentLens reads the session files of coding agents: client files ─► adapter ─► normalized events ─► analyzer ─► report ─► CLI, MCP server and desktop application.

## Commands

Run what covers your change; CI runs the rest.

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
- **Fail soft:** the client formats are partly undocumented. A malformed or unknown record produces a warning and is skipped; it never aborts a scan or panics.
- **Read-only:** adapters never write to client data, and SQLite files are opened read-only. The exceptions, all opt-in and undoable, are `agentlens mcp-setup --write` (ADR 0004) and the application's *Install command line tools* action (ADR 0006, on Windows ADR 0008).
- **Timestamps** are `jiff::Timestamp` (UTC instants) everywhere in the model.
- **Privacy:** tests and fixtures use synthetic data only (no real prompts, file contents, paths of real projects or secrets).
- **Documentation:** `docs/` is the single source; `site/` renders it and copies nothing (ADR 0005).
- Never write the state of work here or in a reference file.

## Branches and decisions

- Cut a branch from `release/next` and target it with the pull request; `main` only receives a finished `release/next`. One branch and pull request per PBI.
- A decision gets the `needs-decision` label: write the ADR with Status: Proposed, then wait for the owner.
- The order of work and the releases are the [milestones](https://github.com/GravionLabs/agentlens/milestones), not a file in the repository.

## Read before

- Before changing `src/` or `src-tauri/`, read `docs/agents-md-refs/application.md`.
- Before changing anything an analysis prints (report types, JSON, snapshots), read the head of `crates/agentlens-core/tests/it/output_contract.rs`.
- Before changing lint or format configuration, suppressing a finding or raising a lint tool, read `docs/agents-md-refs/lint.md`.
- Before changing `.github/` or a dependency version, read `docs/agents-md-refs/workflows.md`.
- Before changing the release build, `GitVersion.yml` or a version number, or before a release, read `docs/agents-md-refs/release.md`.
- Before changing `raycast/`, read the section "Decision" of `docs/adr/0010-raycast-extension.md`.

