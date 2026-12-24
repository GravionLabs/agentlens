# Updates of the desktop application

The application updates itself from the latest GitHub release. It checks only when the user clicks
**Check for updates** (a link in the status bar at the bottom, next to the running version); it makes
no other network call. If a newer version exists, the status bar shows it with its release notes and
**Install and restart** downloads, verifies and installs it.

If something goes wrong, the header says which step failed and shows the error text next to it
(select it to copy):

- **Update check failed**: the check itself did not work.
- **Update failed**: the update was found but could not be installed. It stays available, so
  **Install and restart** can be clicked again.
- **Restart failed**: the update is installed, but the application could not restart itself. Quit it
  and start it again.

While the update downloads, the status bar shows the progress in percent when the size is known.

Common causes: no network connection; the release has no package for this platform (for example a
release without an installer for your operating system or architecture); the download was removed
from the release; the signature does not match the public key.

## Setup

The in-app side is `HxUpdateService` of `@gravionlabs/helix-app`, connected to Tauri by
[helix-tauri](https://github.com/GravionLabs/helix/blob/v23.17.0/docs/HELIX-TAURI.md):

| Part                                       | Where                                 | Purpose                                                                       |
| ------------------------------------------ | ------------------------------------- | ----------------------------------------------------------------------------- |
| `provideTauriUpdater()`                    | `src/app/app.config.ts`               | Connects the service to the plugin; without it no update is found, silently   |
| `provideTauriAppInfo()`                    | `src/app/app.config.ts`               | Reads the version (shown in the status bar) and the channel before the start  |
| `app-update-status`                        | `src/app/ui/update-status.*`          | The status item: **Check for updates**, the result, **Install and restart**   |
| `tauri_plugin_helix::init()`               | `src-tauri/src/lib.rs`                | Checks, installs and restarts; registers `tauri-plugin-updater` itself        |
| `helix:allow-update-check` and `-install`  | `src-tauri/capabilities/default.json` | The only permissions of the plugin; `helix:default` (the storage commands) is not granted |
| `plugins.updater`                          | `src-tauri/tauri.conf.json`           | The public key and the endpoint                                               |

- Nothing calls `HxUpdateService.start()`: there is no check at startup or in the background, only
  when the user clicks. `src/app/app.config.spec.ts` fails when a check runs without a click.
- Do not register `tauri_plugin_updater` as well: the crate sets it up, and twice is an error.
- The crate is a Git dependency by tag in `src-tauri/Cargo.toml`. The tag and all
  `@gravionlabs/helix-*` packages in `package.json` have the same version; raise them together
  (`src/app/app.config.spec.ts` fails otherwise).
- In the sample mode (a browser, the demo) and with the development backend there is no Tauri: the
  update item is hidden, no version is shown, and the service would never find an update.

## Signing

Update packages are signed with a Tauri updater key (this is separate from the operating system code
signing of the macOS installer, see [releasing.md](releasing.md); the Windows installer has none):

- the public key is in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`)
- the private key and its password are the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the release workflow passes them to `tauri-action`
- `src-tauri/tauri.bundle.conf.json` turns on `createUpdaterArtifacts`; only the release workflow
  uses it, so local builds do not need the key
- the endpoint is `https://github.com/GravionLabs/agentlens/releases/latest/download/latest.json`,
  which `tauri-action` uploads with every release

**Keep a backup of the private key and its password.** If they are lost, installed applications can
never update again and users must install a new version by hand.

To make a new key: `pnpm tauri signer generate -w <file>`, then replace the public key in
`tauri.conf.json` and both secrets.

## Limits

- Linux `.deb` and `.rpm` installs are updated through the package manager; the in-app updater
  replaces AppImage, Windows and macOS installs.
- Versions before the first release with an updater key (0.4.0 and older) cannot update themselves.

## Manual test of an update

CI cannot run a real update, and a broken updater cannot be repaired by an update. Test it on Linux,
macOS and Windows before a release that changes the updater (the dependency, the crate, the
capability or the status item). The code that checks and installs is that of the **installed**
version, so the installed build must contain the change.

Preparation, from the branch with the change:

```sh
scripts/stage-sidecars.sh          # Windows: scripts/stage-sidecars.ps1
pnpm tauri build --bundles appimage --config '{"version":"0.0.1"}'   # macOS: dmg, Windows: nsis
```

The endpoint serves the latest *published* release, so this build finds that release as its update.
Install it: run the AppImage from a folder you can write to (the file itself is replaced), drag the
application out of the `.dmg` into Applications, run the setup `.exe`.

On each platform:

| Step                                                  | Expected                                                                              |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Start `0.0.1` and wait a minute                       | The status bar shows `v0.0.1` and **Check for updates**; nothing was checked           |
| Turn the network off, click **Check for updates**     | **Update check failed** with the error text and **Check for updates** again           |
| Turn the network on, click **Check for updates**      | `Version <latest> is available`, the release notes as a tooltip, **Install and restart** |
| Click **Install and restart**                         | The progress runs, the application restarts and shows the new version                |
| Click **Check for updates** in the new version        | **Up to date**                                                                        |

To see a failed install, turn the network off after the check and click **Install and restart**:
**Update failed** with the error text; with the network back, **Install and restart** installs it
without a new check.

Also check per platform:

- **Linux:** the AppImage file is replaced by the new version.
- **macOS:** after the restart the Dock shows one icon, and one instance runs.
- **Windows:** the installer closes the application and starts the new version.

Record the outcome in the [release checklist](release-checklist.md#recorded-runs).
