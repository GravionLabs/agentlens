# Documentation and site

`docs/` is the single source of the documentation; `site/` renders it and copies nothing ([ADR 0005](../adr/0005-documentation-site.md)). `pnpm docs:dev` and `pnpm docs:build`.

The site tests and the site build do not run on every pull request into `release/next`, so run `pnpm test` and `pnpm docs:build` yourself:

- A guide page is a Markdown file in `docs/guide` and a line in the numbered list of `docs/guide/README.md` (that list is the sidebar).
- A new page of the site is also added to the published pages in `site/tests/pages.spec.ts`.

The version of `@gravionlabs/helix-starlight` is pinned on its own, not with the Helix packages of the application.
