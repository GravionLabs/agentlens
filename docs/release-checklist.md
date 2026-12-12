# Release checklist

The paths no automated test covers. Run them by hand for a release and note the outcome under
[Recorded runs](#recorded-runs). The logic behind them that needs no window is tested by `cargo test` (the export write,
the pending update and the answer of an update check, `mcp-setup` on temporary homes, the command line tools); what is
left is the real window, real client installations, a real installed application and the published site.

A failed item becomes a bug issue before the release, or the release notes name it.

## Before the release

Do these on a release candidate: an installer built from the release branch.

### 1. Export from the application

Platforms: Linux, macOS, Windows.

Steps:

1. Open the installed application on a machine with real sessions.
2. In the **Skills** view, open **Export** and choose **CSV**; pick a new file in the save dialog.
3. Repeat with **JSON** and **HTML report**, and with **CSV** in one other view (for example **Cost**).
4. Choose **Export** again and cancel the save dialog, once with a new name and once after selecting an existing file.
5. Choose a place you cannot write to (for example a read-only folder).

Expected:

- the save dialog suggests `agentlens-<view>-<date>.<format>` (`agentlens-report-<date>.html` for the HTML report);
- the chosen file exists, opens in a spreadsheet, editor or browser and shows what the view shows with its filters;
  the application says **Saved** with the path;
- a canceled dialog writes nothing: no new file, the existing file keeps its content and date, no error is shown;
- a place that cannot be written shows `cannot write <path>: …`.

### 2. `agentlens mcp-setup --write` and `--remove` on a real home

Platforms: Linux, macOS, Windows. One run per client that is installed; record a client that is not installed as
skipped. Use the `agentlens` of the release candidate, with `agentlens-mcp` next to it.

| Client      | `--client`    | Configuration file                                  | List the servers                              |
| ----------- | ------------- | --------------------------------------------------- | --------------------------------------------- |
| Claude Code | `claude-code` | none of ours; `claude mcp add` and `remove` are run | `claude mcp list`                             |
| VS Code     | `vscode`      | `mcp.json` in the VS Code user folder               | **MCP: List Servers** in the command palette  |
| Copilot CLI | `copilot-cli` | `~/.copilot/mcp-config.json`                        | `/mcp show` in `copilot`                      |
| OpenCode    | `opencode`    | `~/.config/opencode/opencode.json` (or `.jsonc`)    | `opencode mcp list`                           |

The exact paths on a machine are printed by `agentlens mcp-setup`, which changes nothing.

Steps, for each client:

1. Keep a copy of the configuration file, if there is one.
2. Run `agentlens mcp-setup --write --client <client>` and confirm.
3. Read the file, list the servers in the client and call one tool of `agentlens`.
4. Run `agentlens mcp-setup --remove --client <client>` and confirm.
5. Read the file and list the servers again.

Expected:

- `--write` adds the entry `agentlens` and keeps everything else; for a file that existed, the output names a backup
  `<file>.agentlens-backup-<time>` that exists and equals your copy (Claude Code: no file and no backup of ours);
- the client lists the server `agentlens` and its tools answer;
- `--remove` takes out that entry only, again with a backup when it changes a file; the client no longer lists the
  server and the other entries and settings are as before (the formatting of the file may differ from your copy, a
  file that did not exist before stays with an empty server list, and the backups stay);
- an OpenCode or VS Code file with comments is left untouched with a warning.

### 3. Update check and **Install and restart**

Platforms: AppImage (Linux), the `.dmg` install (macOS), the setup `.exe` (Windows). Not `.deb` and `.rpm`: they are
updated through the package manager (see [Updates of the desktop application](updater.md#limits)).

The update endpoint serves the latest *published* release, so a candidate is tested by building it with a version
lower than that release. From the release branch:

```sh
scripts/stage-sidecars.sh          # Windows: scripts/stage-sidecars.ps1
pnpm tauri build --bundles appimage --config '{"version":"0.0.1"}'   # macOS: dmg, Windows: nsis
```

Steps:

1. Install that build (run the AppImage from a folder you can write to; drag the application out of the `.dmg`; run
   the setup `.exe`).
2. Turn the network off, start the application and click **Check for updates**.
3. Turn the network on and click **Check for updates** again.
4. Click **Install and restart**.
5. After the restart, click **Check for updates** once more.

Expected:

- without a network: **Update check failed** with `Could not check for updates: …`;
- with a network: `Version <latest> is available`, the release notes as a tooltip, and **Install and restart**;
  nothing was checked before the click;
- the update downloads, installs and the application restarts by itself; the status bar shows the new version;
- the last check says **Up to date**.

### 4. Command line tools from the application

Platforms: macOS (`.dmg` install), AppImage, Windows (setup `.exe`).

Steps: in the status bar open **Command line tools**, click **Install command line tools**, open a new terminal and run
`agentlens --version`; then click **Remove command line tools**.

Expected: the terminal finds `agentlens` of this version (after adding the line the application shows, where
`~/.local/bin` is not on `PATH`), and after removing it the links, copies or the `PATH` entry the action made are gone
(see [Download](guide/download.md#install-command-line-tools-macos-and-appimage)).

## After the release

These need the published release or the push to `main`.

### 5. Documentation site and demo on Pages

Platforms: any browser.

Steps:

1. After the release is merged into `main`, wait for the **Pages** workflow run of that push to succeed, both
   **Build the site** and **Deploy** (they are skipped unless the repository variable `DEPLOY_PAGES` is `true`).
2. Open <https://gravionlabs.github.io/agentlens/>, open a guide page that changed in this release, and use the search.
3. Open <https://gravionlabs.github.io/agentlens/app/> (**Try the app**) and visit its views.

Expected: the site shows the text of this release, its pages and search work, and the demo loads with the
**sample data** badge, shows every view and reports no error.

### 6. Update from the previous release

Platforms: AppImage, the `.dmg` install, the setup `.exe`.

Steps: install the **previous** release from GitHub, click **Check for updates**, then **Install and restart**.

Expected: it offers the new version, verifies and installs it (this covers the published `latest.json` and the
signatures) and restarts showing the new version.

## Recorded runs

One row per release and platform. Result: `pass`, or `fail` with the item numbers and the bug issues; name skipped
items.

| Release | Date | Platform | Result | Notes |
| ------- | ---- | -------- | ------ | ----- |
|         |      |          |        |       |
