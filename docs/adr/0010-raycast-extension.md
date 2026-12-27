# 0010: The Raycast extension: place, data access and tooling

- Status: Proposed (waiting for the owner's acceptance)
- Context: PBI #405, Feature #404; implementation in #406 to #410, the envelope of #599, Store submission and the Vicinae test in #600
- See also: [ADR 0007](0007-helix-ui.md) (the Angular application and its tooling), [ADR 0004](0004-mcp-server.md) (the MCP server, which the extension does not use)

## Context

AgentLens is a command line tool, an MCP server and a desktop application. A Raycast extension would give the CLI's analyses a launcher entry: a command that runs an analysis and shows its result inside Raycast. The extension is React and TypeScript, built with `@raycast/api` 2.x, and needs three decisions before the first line of it is written:

- **Place.** Where the code lives and which copy is the source of truth.
- **Data.** How the extension reads the analyses and how it learns the version of the data it reads.
- **Tooling.** How a React/TypeScript package sits next to the Angular application without sharing its lint, format or test runs.

Facts the decisions rest on:

- The JSON of the command line carries no schema version. `agentlens <command> --format json` prints the report itself, without an envelope (`docs/guide/compatibility.md`, "The schema version"). Only the MCP results and the application's commands wrap the report as `{ schema_version, data, warnings, errors }` (`agentlens_core::api::Answer`; `report::SCHEMA_VERSION` is 2). Pull request #599 adds an opt-in envelope to the CLI (`--envelope`), so the extension can read the version without a second interface.
- The output of every analysis is a contract: `crates/agentlens-core/tests/it/output_contract.rs` snapshots it, and a breaking change raises `report::SCHEMA_VERSION` (`docs/agents-md-refs/output-contract.md`).
- `ray build` and `ray lint` are plain Node programs and run on Linux, so a CI job on `ubuntu-24.04` is possible. `ray lint` also checks the manifest `author` against the Raycast accounts online.
- The root tooling is oxlint (`.oxlintrc.json`), oxfmt (`.oxfmtrc.json`) and ESLint for the Angular templates only (`eslint.config.mjs`). There is no Prettier in the repository.

## Options

Place:

1. **`raycast/` in this repository**, as a separate npm package outside the pnpm workspace. The CLI and the extension change in one pull request when the JSON changes, and the contract tests sit next to the data.
2. **A separate repository.** Independent history and release, but a second place for the JSON contract, and every CLI change needs a cross-repository pull request.
3. **Only the `raycast/extensions` monorepo.** The Store's own place, but the source would live where the CLI cannot be tested with it, and the repository of the tool would have no copy.

Data access:

1. **The CLI with `--format json`.** Uses the tool the user already installs; the binary path is a preference of the extension.
2. **The MCP server.** Structured results, but it needs an MCP client inside Raycast and a registration step that the extension should not write (ADR 0004 keeps that step opt-in).
3. **A small local HTTP endpoint.** A new long-running process and a new port to protect, for data the CLI already prints.

Tooling:

1. **Shared root tooling** (oxlint, oxfmt, the root Vitest run). One configuration, but `@raycast/eslint-config` and Prettier would have to join the root, and the Angular tooling would have to accept the React rules.
2. **Its own tooling inside `raycast/`**, as `ray lint` expects: ESLint with `@raycast/eslint-config` and Prettier. The root runs ignore the folder.

## Decision

- **Place: `raycast/` in this repository.** A separate npm package with its own `package-lock.json`, outside the pnpm workspace. `raycast/` is the source of truth for the extension.
- **Data: the CLI with `--format json`**, the binary path as a preference. The extension does not use the MCP server or an HTTP endpoint.
- **Schema version: through the opt-in envelope (`--envelope`, #599).** The extension accepts `schema_version` 2. For a newer version it asks the user to update the extension; for an older version, or a CLI without the flag, it asks the user to update AgentLens.
- **Release: local import only** for this Feature (`npm run dev` or `ray build`, then *Import Extension* in Raycast). A pull request to `raycast/extensions` and the Store submission are a later issue (#600); when it comes, the copy in the Store is generated from `raycast/` and is never edited there.
- **Linter and formatter: ESLint with `@raycast/eslint-config` and Prettier**, as `ray lint` expects. The root `oxlint`, `oxfmt`, ESLint and Vitest runs ignore `raycast/`.
- **CI: a job of its own** on `ubuntu-24.04` that runs ESLint, the tests and `ray build`. `ray lint` is left out until the manifest has a real `author`, because it checks the author online.
- **Manifest `author`: a placeholder** until a Raycast account name exists for the Store submission.

## Consequences

- The extension is a separate npm package. It is not in `pnpm-workspace.yaml`, its dependencies are not in the root `package.json`, and a root `pnpm install` does not install them.
- The JSON contract is the only interface between the extension and AgentLens. A change to a report goes through the output contract and `SCHEMA_VERSION`, as for any other client; the extension follows the envelope's `schema_version` and never parses a CLI output that has none.
- A CLI without `--envelope` (an older AgentLens) is reported as unsupported, not read as best effort.
- Until the Store submission, the extension reaches users only by a local import from a clone of this repository. The release of the extension follows the repository's releases, not Raycast's review.
- CI runs the extension's checks in a job of its own, so a failing extension does not turn the CLI workflow (`ci.yml`) red. The job needs Node.js only, no system libraries.
- `AGENTS.md` links this record. The manifest `author` and the `ray lint` step are a known gap until the Store submission (#600).

## Follow-up

- #406: the scaffold under `raycast/`, following the decisions above.
- #599: the opt-in envelope the extension reads the version from.
- #600: Store submission, screenshots and the Vicinae test.
