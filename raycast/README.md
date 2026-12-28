# AgentLens for Raycast

See what your coding agents cost, from Raycast: today's cost in the menu bar, the sessions by cost, and the skills that were used and the ones nobody used.

The extension runs the `agentlens` command line tool and shows its report. It does not read client files itself.

## Requirements

- macOS or Windows (Raycast runs there).
- AgentLens installed, with `agentlens` on your `PATH` or in an installer location. See the [Download](https://gravionlabs.github.io/agentlens/guide/download) page.
- Node.js and npm, to build the extension from this repository.

The extension is not in the Raycast Store. Install it by local import.

## Install

```sh
cd raycast
npm ci
npm run dev
```

Then, in Raycast, run **Import Extension** and choose this `raycast` folder.

## Preference

**AgentLens Path**: the full path of the `agentlens` command line tool. Leave it empty to look for `agentlens` on `PATH` and in the installer locations. Set it when Raycast does not find the tool, for example on macOS.

## Commands

- **AgentLens Cost** (menu bar): today's cost, with the last 7 and 30 days in its menu. Refreshes every 10 minutes.
- **Sessions by Cost**: the sessions, the most expensive first. Period and source filters.
- **Skill Usage**: the skills that were used, and the installed ones nobody used. Period, source and project filters.

Estimated amounts are marked with `~`; `n/a` means the client does not record the value. See the [measured and estimated](https://gravionlabs.github.io/agentlens/guide/measured-and-estimated) page.

Full guide: [The Raycast extension](../docs/guide/raycast.md).

## Development

```sh
npm ci
npm run lint
npm test
npm run build
```
