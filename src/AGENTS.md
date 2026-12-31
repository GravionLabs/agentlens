# Application UI

- Follow `docs/STYLEGUIDE.md` and the base guide it names.
- A new setting is an item registered in `src/app/core/settings.ts`, not a status-bar toggle or a hand-built page; its `get` and `set` go through a service in `src/app/core`.
- A new UI or chart dependency needs a decision (ADR 0007).
