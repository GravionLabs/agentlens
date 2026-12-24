# 0011: The window frame is the app shell of helix-app

- Status: Proposed (waiting for the owner's acceptance)
- Context: PBI #651, Feature #649; supersedes the shell decision of [ADR 0009](0009-settings-view-on-helix-desktop.md); extends [ADR 0007](0007-helix-ui.md)

## Context

The application framed its views with `helix-app-layout` of `@gravionlabs/helix-shell`, the layout of a web page: a grouped navigation rail, a page header with the global actions and a status bar. ADR 0009 adopted `@gravionlabs/helix-desktop` (since helix 23 `@gravionlabs/helix-app`, #650) for its settings view only and ruled a shell migration out.

The other GravionLabs desktop apps (nixe, poimen, gantry) frame their windows with `HxAppShell` of helix-app: a toolbar, an activity bar, one sidebar, the content and a status bar. AgentLens is a desktop application too, and the settings route (#582) and the updater (#652) are the next parts that the frame of helix-app already has a place for. The owner decided where the ten views in three sections and the glossary go (issue #651, Option A).

## Decision

- **The window frame is `HxAppShell`** of `@gravionlabs/helix-app/frame`, with `hx-app-toolbar`, `hx-activity-bar`, one sidebar and `hx-status-bar`. `angular.json` loads `styles.css` and `frame.css` of helix-app after helix-ui. This supersedes "The application does not migrate its shell to helix-desktop" of ADR 0009; the rest of ADR 0009 stands.
- **Navigation:** the activity bar has one entry per section (Data, Optimize, Analyze) at the top and Glossary at the bottom (Settings joins it there with #582). A section lists its views in the sidebar, and a click on a view opens its route; Glossary opens its route directly. The selected entry follows the router URL, so a deep link, a reload and Back select the section of the open view. The routes and their hash URLs stay as they are.
- **Toolbar:** the filter bar and Refresh. The toolbar grows to the height of the filter bar's controls (the frame's bar is one line of text high).
- **Status bar:** the brand, the version (`HxStatusVersion`), the sample note, and the app's own controls (sample badge and link, token format, interface size, command line tools, update state) as one end item.
- **Kept from helix-shell:** `HelixPageHeader` and `HelixStatCard` (`PageHeader`, `StatCards`); helix-shell stays a dependency until they are replaced.

## Consequences

- The window looks and works like the other GravionLabs desktop apps; the page header of the former layout (title of the view, global actions) is gone, and each view keeps its own `app-page-header`.
- The window minimum of `src-tauri/tauri.conf.json` (900 × 500) stays above `HX_WINDOW_MIN_WIDTH` and `HX_WINDOW_MIN_HEIGHT` of helix-app (720 × 480).
- `src/styles.css` overrides the height and the slot widths of the toolbar, so the filter bar fits and takes the free width (a deviation in `docs/STYLEGUIDE.md`).
- The mobile shell (`HxMobileShell`), a remembered sidebar width (`HxLayoutState`) and the `HxStatusUpdate` item (#652) are not part of this decision.

## Note: `helix-shell` is gone (#702)

2026-12-24, following [ADR 0041 of helix](https://github.com/GravionLabs/helix/blob/v23.17.0/docs/adr/0041-helix-app-takes-over-helix-shell.md): the frame comes from `@gravionlabs/helix-app/workbench` (formerly `/frame`; `angular.json` loads `workbench.css`, formerly `frame.css`) and the status bar from `@gravionlabs/helix-app`. `PageHeader` and `StatCards` use `hx-page-header` and `hx-stat-card` of `@gravionlabs/helix-ui`, so `@gravionlabs/helix-shell`, its stylesheet and `@ngrx/signals` are removed; this replaces "Kept from helix-shell" above. `primeicons` stays for the icons the application passes to the frame. The element defaults and the `.card` frame that stylesheet brought are now `src/styles/base.css`. The decision to frame the window with `HxAppShell` is unchanged.
