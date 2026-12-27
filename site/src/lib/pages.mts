/** Which files of `docs` are pages of the site, and at which address each one is. */

/**
 * The pages, relative to `docs`. Decisions, the style guide for contributors and the files
 * that AGENTS.md refers to stay on GitHub.
 */
export const PAGE_PATTERN = ["**/*.md", "!adr/**", "!STYLEGUIDE.md", "!agents-md-refs/**"];

/**
 * The id of the page of a file (`guide/download.md` gives `guide/download`). `docs/index.md` is the
 * home page, and `guide/README.md`, which GitHub shows for the folder, is the home of the guide.
 */
export function pageId(entry: string): string {
  return entry.replace(/\.md$/, "").replace(/^guide\/README$/, "guide/index");
}

/** The path of the page of a file below the `base`: `/`, `/guide/`, `/guide/download`. */
export function routeOf(entry: string): string {
  return `/${pageId(entry).replace(/(^|\/)index$/, "$1")}`;
}

/** The title of a page without one in its front matter: its first `# ` heading. */
export function titleOf(markdown: string): string | undefined {
  return /^#\s+(.+?)\s*$/m.exec(markdown)?.[1]?.replaceAll("`", "");
}
