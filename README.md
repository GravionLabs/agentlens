# AgentLens

Analyze the local session data of coding agents (Claude Code, OpenCode, GitHub Copilot CLI and Copilot Chat in VS Code) and answer questions such as:

- Which installed skills are actually used, and how many tokens do they cost?
- How much context do tool definitions, MCP servers and instruction files add to every request?
- What do sessions cost per project, branch or issue, and how do the clients compare?

AgentLens only reads files that the clients already write, and it shows for every number whether the client measured it or AgentLens estimated it (`~`). Nothing is sent anywhere unless you ask for it ([Privacy](docs/guide/privacy.md)). It comes as a command line (`agentlens`), a desktop application and an MCP server (`agentlens-mcp`) that lets an agent ask for the results itself.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/public/screenshots/skills-dark.png">
  <img src="site/public/screenshots/skills-light.png" alt="The Skills view: skills used and installed, their token overhead and a cost split chart, on sample data">
</picture>

## Documentation

The guide is a website at <https://gravionlabs.github.io/agentlens/> (with the application as a live demo on sample data) and lives in [`docs/guide`](docs/guide/README.md):

| Page                                                          | About                                                                      |
| ------------------------------------------------------------- | -------------------------------------------------------------------------- |
| [Download](docs/guide/download.md) | the application, the command line and the MCP server |
| [Getting started](docs/guide/getting-started.md)              | install, first commands, filters                                           |
| [Sources](docs/guide/sources.md)                              | which agents are read, where their files are, what each one reports        |
| [Measured and estimated](docs/guide/measured-and-estimated.md) | how to read a number                                                       |
| [The analyses](docs/guide/analyses.md)                        | skills, advice, tips, context, unused, flow, cost, efficiency, compare, trend, resources, timeline |
| [Reports and export](docs/guide/reports-and-export.md)        | JSON, CSV, the offline HTML report                                         |
| [Budgets](docs/guide/budgets.md)                              | what a day, a week or a month may cost, and a script that stops there      |
| [The current session](docs/guide/live.md)                     | `agentlens status`: one line for a status line or a prompt                 |
| [The desktop application](docs/guide/application.md)          | views, filters, export, updates                                            |
| [The MCP server](docs/guide/mcp-server.md)                    | tools, and `agentlens mcp-setup` to register it in your agent              |
| [The Raycast extension](docs/guide/raycast.md)                | the cost in the menu bar, sessions by cost, skill usage (local import)     |
| [Exact token counts](docs/guide/exact-tokens.md)              | the opt-in `--exact` mode                                                  |
| [Glossary](docs/guide/glossary.md)                            | overhead, baseline, carry and the other terms                              |

## Installation

Download the archive for your platform (and the installer of the application) from the [latest release](https://github.com/GravionLabs/agentlens/releases/latest), unpack it and put `agentlens` and `agentlens-mcp` on your `PATH`. The [Download](docs/guide/download.md) page has direct links, how to verify them and what to know about the macOS and Windows installers (macOS is signed and notarized, Windows is not). To build from source: `cargo install --path crates/agentlens-cli` (and `--path crates/agentlens-mcp`). Such a build is not a release: `--version` reports `0.0.0-dev+<commit>`, or `0.0.0-dev` when git is not available while building.

## Agent skills

The stack skills are committed (`.claude/skills`, `.agents/skills`, `skills-lock.json`), so a fresh clone has them. Update them with `npx skills update`; `/skills-manage` adds groups.

## Usage

```sh
agentlens scan                       # which sources exist, how many sessions
agentlens skills --since 30d         # skill usage and token cost
agentlens unused --days 30           # installed skills, agents and MCP servers nobody used
agentlens cost --since 30d           # cost per model, measured vs. computed
agentlens resources --since 30d      # peak memory and CPU time, from poimen
agentlens budget --check             # exit status 3 when a budget is exceeded
agentlens status                     # one line: cost, tokens and context of the current session
agentlens report --html report.html  # one self-contained page that works offline
agentlens mcp-setup                  # how to register the MCP server in your agent
```

Every command takes `--since`, `--until` (closes the period, for example `--since 2026-10-01 --until 2026-11-01`), `--tz <NAME>` (time zone of dates and days, default the system's), `--source`, `--project`, `--session <ID>` (one session) and `--format table|json|csv`; `agentlens --help` lists them all (`budget` ignores all of these filters but `--tz`: the budgets define the window and the selection; [`status`](docs/guide/live.md) is about one session of now).

## Layout

| Path                    | Purpose                                                        |
| ----------------------- | -------------------------------------------------------------- |
| `crates/agentlens-core` | normalized event model, adapters, analyzers, the shared API    |
| `crates/agentlens-cli`  | the `agentlens` binary                                         |
| `crates/agentlens-mcp`  | the `agentlens-mcp` binary, the analyses as MCP tools          |
| `src-tauri`             | the desktop application (Tauri 2), a thin shell over the core  |
| `src`                   | the application frontend (Angular 22)                          |
| `site`, `docs`          | the documentation site (Starlight) and its Markdown            |

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --exclude agentlens-app --all-targets -- -D warnings
cargo test --workspace --exclude agentlens-app
pnpm lint && pnpm format:check && pnpm test && pnpm build   # application and site
pnpm tauri dev                                              # the application with live reload
pnpm docs:dev                                               # the documentation site
pnpm screenshots                                            # the pictures of the README and the site
pnpm test:e2e                                               # the browser check of the contrast (docs/STYLEGUIDE.md)
```

See [AGENTS.md](AGENTS.md) for the working conventions, and the [milestones](https://github.com/GravionLabs/agentlens/milestones) for the order of work and the releases.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
