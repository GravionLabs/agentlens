# Lint and format

Decision: ADR 0006 of GravionLabs/skills. oxfmt formats the frontend and the site; `pnpm lint` runs oxlint, ESLint (Angular templates only, because oxlint cannot parse them) and Stylelint with the Helix lint preset.

- Suppress a TypeScript finding with `// oxlint-disable-next-line <rule>` with the reason in a comment above it, a template finding with `<!-- eslint-disable-next-line <rule> -->`. A rule turned off or lowered in `.oxlintrc.json` carries its reason in a comment.
- An exception to the Helix preset is an entry with `files` (no globs), `rules` and a `reason` in `scripts/lint/helix-allow.json`.
- JS plugins are alpha, so oxlint, oxlint-tsgolint, oxfmt and `@angular-eslint/eslint-plugin` are pinned to exact versions: raise them together and only with a green probe (`src/testing/lint-probe.spec.ts`). The same holds for `stylelint`, `postcss-angular` and `@gravionlabs/helix-lint`.
