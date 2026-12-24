# 0009: Settings view on helix-desktop

- Status: Accepted (owner decision on GravionLabs/helix#1274); superseded in part by [ADR 0011](0011-window-frame-on-helix-app.md) (the shell)
- Context: PBI #580, Feature #578, Objective [GravionLabs/helix#1274](https://github.com/GravionLabs/helix/issues/1274); extends [ADR 0007](0007-helix-ui.md)

## Context

Objective GravionLabs/helix#1274 asks that the settings of every GravionLabs desktop app built on Angular look and work the same: a search field and a tree of groups and pages, a breadcrumb, sectioned pages, theme Light/Dark/System and helix-ui controls only. helix ships this as the settings view (`hx-settings-view`) of `@gravionlabs/helix-desktop`, from release 22.12.0 (milestone M008). ADR 0007 adopts only helix-ui and helix-shell, and a UI dependency beyond it needs a decision.

## Decision

- **helix-desktop is adopted for its settings view only**, from the main entry `@gravionlabs/helix-desktop`. The application does not migrate its shell to helix-desktop; the shell stays helix-shell.
- **Settings open as their own route.** helix-shell has no tab area, so there is no settings tab.
- **Theme:** Light, Dark and System are set through `HxTheme.mode`.
- **Persistence stays in the application's services**, behind the `get` and `set` of the setting items.

## Consequences

- `@gravionlabs/helix-desktop` is a dependency, pinned to the same exact version as helix-ui, helix-shell and helix-lint; helix publishes them in lockstep and they are raised together. Its peers `@tauri-apps/plugin-process` and `@tauri-apps/plugin-updater` are optional and not needed by the main entry.
- No other helix-desktop part (shell, activity bar, Tauri entry `./tauri`) is covered: using one needs a new decision.
- Setting the theme through `HxTheme.mode` replaces the app's own OS watcher, which also followed a `data-theme` attribute: removed in #581, before the setting exists. Since 22.12.0 `HxTheme` follows the system by default too.
- This change only adds the dependency; no symbol of it is used yet, so the bundle is unaffected.
- 2026-12-12 (#650): the settings view now comes from `@gravionlabs/helix-app` (helix 23 replaced helix-desktop, [migration note](https://github.com/GravionLabs/helix/blob/v23.1.2/docs/MIGRATION-helix-app.md)); the decision itself is unchanged.
- 2026-12-24 (#702): `helix-shell` is removed; "the shell stays helix-shell" and "helix-shell has no tab area" above are history ([ADR 0011](0011-window-frame-on-helix-app.md)). The settings are still their own route.
