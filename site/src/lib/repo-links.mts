import { existsSync, statSync } from "node:fs";
import { posix, relative, resolve } from "node:path";
import { visit } from "unist-util-visit";
import { routeOf } from "./pages.mts";

/** Where the repository is, for links to files that are not pages of the site. */
export const REPO_URL = "https://github.com/GravionLabs/agentlens";
export const REPO_BRANCH = "main";

/**
 * The pages of the site that a link leads to, as paths in the repository: the guide, the reference
 * documents and the spikes. A link to another document goes to GitHub.
 */
export function isSitePage(repoPath: string): boolean {
  return (
    (repoPath.startsWith("docs/guide/") && repoPath.endsWith(".md")) ||
    repoPath === "docs/index.md" ||
    repoPath === "docs/telemetry.md" ||
    repoPath === "docs/updater.md" ||
    (repoPath.startsWith("docs/spikes/") && repoPath.endsWith(".md"))
  );
}

/** What a link needs to know about the files of the repository; replaced in tests. */
export interface RepoFiles {
  /** `file`, `directory`, or null when there is nothing at that path of the repository. */
  kind(repoPath: string): "file" | "directory" | null;
}

/** The files of this repository on disk (`repoRoot` is its top folder). */
export function repoFilesOnDisk(repoRoot: string): RepoFiles {
  return {
    kind(repoPath) {
      const full = resolve(repoRoot, repoPath);
      if (!existsSync(full)) return null;
      return statSync(full).isDirectory() ? "directory" : "file";
    },
  };
}

/** Not a path of the repository: another site, an anchor, or an address on this site (`/app/`). */
const EXTERNAL = /^([a-z][a-z0-9+.-]*:|\/|#)/i;

/**
 * The address a link of a page should have. A link to another page of the site stays as it is. A link
 * to anything else in the repository (a source file, an ADR, a fixture) becomes a link to GitHub,
 * because the site does not contain it. `relativePath` is the page, relative to the `docs` folder
 * (`guide/index.md`).
 */
export function repoLink(href: string, relativePath: string, files: RepoFiles): string {
  if (EXTERNAL.test(href)) return href;
  const [target, ...rest] = href.split(/(?=[?#])/);
  if (!target) return href;
  const suffix = rest.join("");
  const repoPath = posix.normalize(posix.join("docs", posix.dirname(relativePath), target));
  if (repoPath.startsWith("../")) return href;
  if (isSitePage(repoPath)) return href;
  const path = repoPath.replace(/\/$/, "");
  const kind = files.kind(path);
  if (!kind) return href;
  return `${REPO_URL}/${kind === "directory" ? "tree" : "blob"}/${REPO_BRANCH}/${path}${suffix}`;
}

/**
 * The address of a link on the built site. Starlight does not resolve `.md` links, so this does:
 * {@link repoLink} first, then a link to a page becomes its route below `base` (`modelling.md` on a
 * guide page gives `<base>/guide/modelling`). A root link (`/app/`) gets `base`. A link that leads
 * nowhere stays as it is, so the link check fails the build.
 */
export function siteLink(href: string, page: string, files: RepoFiles, base: string): string {
  const prefix = base.replace(/\/$/, "");
  if (href.startsWith("/") && !href.startsWith("//")) {
    return href.startsWith(`${prefix}/`) ? href : `${prefix}${href}`;
  }
  const out = repoLink(href, page, files);
  if (EXTERNAL.test(out)) return out;
  const [target = "", ...rest] = out.split(/(?=[?#])/);
  if (!target.endsWith(".md")) return out;
  const repoPath = posix.normalize(posix.join("docs", posix.dirname(page), target));
  if (!isSitePage(repoPath)) return out;
  // As Starlight writes its own links: no trailing slash, except for the home page.
  const route = routeOf(repoPath.slice("docs/".length)).replace(/(?<=.)\/$/, "");
  return `${prefix}${route}${rest.join("")}`;
}

/**
 * The address of a picture on the built site: a picture below `site/public` is served from the root
 * of the site, so its relative path (which GitHub follows) becomes that address below `base`.
 */
export function siteImage(src: string, page: string, base: string): string {
  if (EXTERNAL.test(src)) return src;
  const [target = "", ...rest] = src.split(/(?=[?#])/);
  const repoPath = posix.normalize(posix.join("docs", posix.dirname(page), target));
  if (!repoPath.startsWith("site/public/")) return src;
  const prefix = base.replace(/\/$/, "");
  return `${prefix}/${repoPath.slice("site/public/".length)}${rest.join("")}`;
}

/** The parts of the Markdown tree (mdast) that the plugin reads and changes. */
export interface MarkdownNode {
  type: string;
  depth?: number;
  url?: string;
  children?: MarkdownNode[];
}

/** The parts of the file (vfile) that the plugin reads and changes. */
export interface MarkdownFile {
  path?: string;
  data?: { astro?: { frontmatter?: Record<string, unknown> } };
}

export interface RepoLinksOptions {
  /** The top folder of the repository; the pages are below its `docs`. */
  repoRoot: string;
  /** The `base` of the site. */
  base: string;
  files?: RepoFiles;
}

/**
 * What starlight-links-validator reads from the front matter of a rendered page (the page itself is
 * made from the data of the content collection, which this does not change): `slug`, because it
 * takes the address of a page from its place below `src/content/docs` and these pages are elsewhere,
 * and the hero links with `base`, which the hero adds only when it renders.
 */
function prepareForLinkCheck(frontmatter: Record<string, unknown>, page: string, base: string) {
  frontmatter["slug"] = routeOf(page).slice(1) || "/";
  const hero = frontmatter["hero"] as { actions?: { link: string }[] } | undefined;
  if (!hero?.actions) return;
  const prefix = base.replace(/\/$/, "");
  const actions = hero.actions.map((action) =>
    action.link.startsWith("/") ? { ...action, link: `${prefix}${action.link}` } : action,
  );
  frontmatter["hero"] = { ...hero, actions };
}

/**
 * The remark plugin of the site: every link of a page goes through {@link siteLink}, and the first
 * `# ` heading is dropped, because Starlight renders the title of the page itself.
 */
export function remarkRepoLinks({ repoRoot, base, files }: RepoLinksOptions) {
  const repo = files ?? repoFilesOnDisk(repoRoot);
  const docs = resolve(repoRoot, "docs");
  return (tree: MarkdownNode, file: MarkdownFile) => {
    if (!file.path) return;
    const page = relative(docs, file.path).replaceAll("\\", "/");
    if (page.startsWith("../")) return;
    const frontmatter = file.data?.astro?.frontmatter;
    if (frontmatter) prepareForLinkCheck(frontmatter, page, base);
    const children = tree.children ?? [];
    const title = children.findIndex((node) => node.type === "heading" && node.depth === 1);
    if (title !== -1) children.splice(title, 1);
    visit(tree, (node: MarkdownNode) => {
      // `definition` is the target of a reference link (`[text][name]`).
      if ((node.type === "link" || node.type === "definition") && node.url) {
        node.url = siteLink(node.url, page, repo, base);
      }
      if (node.type === "image" && node.url) node.url = siteImage(node.url, page, base);
    });
  };
}
