# Desktop application

- A change in a core report type needs a matching change in `src/app/core/types.ts`.

## UI

- Before changing UI, read [docs/STYLEGUIDE.md](../STYLEGUIDE.md).
- chart.js via `HxChart` is the chosen stack for a chart built on a library. A new UI or chart dependency needs a decision ([ADR 0007](../adr/0007-helix-ui.md)).
- `src/styles/base.css` holds the element defaults and the `.card` frame the views are built on.
- A new setting is an item registered in `src/app/core/settings.ts` (on a page of the registry, or in an `extraSections` entry of the Appearance page through `provideHxSettings`), not a new status-bar toggle or a hand-built page; its `get` and `set` go through a service in `src/app/core`. Single values save on change; only a form of dependent fields gets a section with a Save button.
- Take gaps and paddings from the spacing tokens (`--h-space-*`), not from literal values.
