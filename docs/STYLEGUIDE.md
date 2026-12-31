Extends: node_modules/@gravionlabs/helix-ui/styleguide/STYLEGUIDE.md

# UI style guide

Binding for every UI change of the application (`src`). Read the base guide named above first (installed by `pnpm install`; [helix-ui 23.24.0](https://github.com/GravionLabs/helix/blob/v23.24.0/docs/styleguide/STYLEGUIDE.md)), then this file. This file holds only the rules of AgentLens and its deviations; where it says nothing, the base applies. A deviation not listed here needs a reason in the PR. The standalone report (`crates/agentlens-core/assets/report.html`) is not covered.

## Color

- A chart series takes its color from `--c-baseline`, `--c-load`, `--c-carry` or `--c-follow`; a series that appears in several charts or legends keeps the same one.
- Palette, decided in [#557](https://github.com/GravionLabs/agentlens/issues/557): the app uses the Helix default palette and components read Helix tokens directly; `src/helix-theme.css` overrides shape and type only. Only the `--c-*` series are literals, in `src/styles/chart-colors.css`.
- A status color in the app's own markup is `--h-tag-warn-color` (estimates, warnings), `--h-tag-danger-color` (errors, a change for the worse) or `--h-tag-success-color` (a change for the better): Helix has no semantic status token, and these are readable as text in light and dark.

## Measured and estimated values

The data rule is in [AGENTS.md](../AGENTS.md#rules) (*Measured vs. estimated*); these are its rules for the screen.

- Format tokens, money, shares and durations with `src/app/core/format.ts`, which writes the tilde of an estimate and `n/a` for a missing value. A value the client does not record is never shown as `0`.
- An estimate in a view also has the class `est` (the warning color), next to the tilde and never instead of it. An `n/a` value is not marked.
- A chart draws estimates hatched and measured values solid, and the text above it says so.
- A view that shows estimates explains the tilde in the details of its page header.

## Data density

- Rows of data with columns are an `hx-data-table` with an `ariaLabel` and an `emptyMessage`; numeric columns are right-aligned.
- A table with a column that can be `n/a` and is sortable sorts with `nullsLast` (`src/app/ui/sort.ts`).
- A table that can grow long paginates only above one page (`[paginator]="rows.length > pageSize"`).
- A cell stays one line: a path shows its last two segments (`shortPath`, `pathLabel`) with the full path as tooltip, and a rounded token count carries the exact one (`exactTokens`).

## Filter bar and page header

- The filters that apply to every view (period, sources, project, roles, comparison) are in the filter bar only, which sits in the toolbar of the shell (`hx-app-toolbar`) next to Refresh. A setting of one view stays in that view.
- The filter bar is one row: it shrinks and scrolls, it never wraps or changes the height of the toolbar. Its errors show below the toolbar.
- The activity bar selects a section and the sidebar lists its views; both only navigate ([ADR 0011](adr/0011-window-frame-on-helix-app.md)).
- An analysis view starts with `app-page-header`: title, one-sentence summary, the explanation behind *Explain*, and the export menu when the view can be exported.

## View toggles and filters

- Switching what one table shows is an `hx-select-button` with an `ariaLabel` and `[allowEmpty]="false"` (Context). Separate panels are `hx-tabs` (Flow).
- A boolean filter of a view is an `hx-switch` in an `hx-field` above the table it filters (Skills, Unused).

## Forms

- The *What if* form of the cost view (`src/app/features/cost/cost.html`) is the reference form: copy its structure for a new form. It is a single narrow column of `hx-field`s with a text *Clear* next to the submit button, and an entry that the core rejects shows its error below the field.

## Lint

`pnpm lint` and CI enforce the base guide with the Helix lint preset: no raw control in a template, no literal color, font sizes from the type scale, no component CSS for a native control or a `.btn*` class, no color token of a control set by the app, `hxForm` on a form with fields, and the button hierarchy. An exception is an entry with a reason in `scripts/lint/helix-allow.json`: one entry per file and rule, listed under Deviations when it departs from the base guide. See [lint.md](agents-md-refs/lint.md).

## Contrast of controls

axe-core does not measure the border of a control, so a browser check does: `pnpm test:e2e` (once before: `pnpm exec playwright install chromium`). It starts the demo as `pnpm screenshots` does, opens the views of `scripts/screenshots/views.mjs`, a form with an error, the custom period, an open dialog (date range picker) and an open menu (export) in light and dark, and runs axe-core (WCAG 2.2 A and AA) and `@gravionlabs/helix-lint/contrast` (3:1, WCAG 1.4.11). The job `contrast` of `app.yml` runs it on every pull request.

A finding is fixed: leave the color to Helix, or use `--h-border-control` for a control of the app. Only what the app cannot fix goes into `e2e/baseline.json`. An entry is named by the finding (`control <element>`, `not-measured <element>` or `axe <rule> <element>`) and needs:

- `reason`: why it stays and whose it is to change;
- `found`: each screen with the number of findings as `[light, dark]`.

More findings than listed fail, and so do fewer, and an entry that names no screen of the run: the baseline only shrinks.

## Deviations

| Base rule | This project | Reason |
| --- | --- | --- |
| STYLEGUIDE.md, Tokens: no literal colors in app CSS | The chart series `--c-*` are literals | Helix has no chart tokens ([#557](https://github.com/GravionLabs/agentlens/issues/557)) |
| color.md, Status: app CSS shows a status with a Helix component | Text and timeline markers of the app read the `--h-tag-*-color` tokens | An estimate or a trend is a value in a table or card, not a tag; it keeps its tilde or sign next to the color |
| color.md, Primary: `--h-primary-color` colors the text of a link only | It also colors the load progress bar, the timeline series, the model switch marker and the highlighted borders (page header details, glossary entry, help link) | They carried the former accent; the app has no other highlight color |
| STYLEGUIDE.md, Components: use the Helix component before you build one (`hx-chart`) | The stacked bars and the timeline are hand-written SVG; the other hand-written parts are listed in the ADR | Owner decision in [ADR 0007](adr/0007-helix-ui.md) |
| STYLEGUIDE.md, Components: a form control sits in an `hx-field` with a `label` | The filter bar has `<label for>` elements that are hidden visually; the comparison switch has a visible label | The toolbar has no room to show the labels |
| STYLEGUIDE.md, Tokens: change a look by a token, never the CSS of a Helix component | `src/styles.css` sets the height and the slot widths of the shell's toolbar | The toolbar of helix-app is one line of text high; the filter bar's controls need more, and it takes the free width |
| STYLEGUIDE.md, Tokens: change a look by a token, never the CSS of a Helix component | `ui/page-header.ts` sets the size and margin of the title of `hx-page-header` | Helix styles the title in a cascade layer, so the `h2` rule of the app would win over it |
| STYLEGUIDE.md, Components: the Helix component owns the look of a control; type scale for font sizes | `src/styles/base.css` resets the native controls to the inherited font (`@layer base`), and an `h3` without a size of its own is 1.75rem | The views relied on both from the stylesheet of helix-shell (#702), and they look as before |
