// The documentation site: Astro Starlight with the Helix theme, reading `docs/` in place
// (docs/adr/0005-documentation-site.md).
import { copyFileSync, mkdirSync, readFileSync, renameSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { unified } from "@astrojs/markdown-remark";
import starlight from "@astrojs/starlight";
import helixStarlight from "@gravionlabs/helix-starlight";
import { defineConfig } from "astro/config";
import starlightLinksValidator from "starlight-links-validator";
import { remarkRepoLinks, REPO_URL } from "./src/lib/repo-links.mts";
import { sidebarOf } from "./src/lib/sidebar.mts";

const repoRoot = fileURLToPath(new URL("..", import.meta.url));
// `/<repository>/` on GitHub Pages; the workflow sets SITE_BASE.
const base = process.env["SITE_BASE"] ?? "/";
const prefix = base.replace(/\/$/, "");
const readme = readFileSync(new URL("../docs/guide/README.md", import.meta.url), "utf8");
// Not checked: `/app/` is added after the build, and the home page keeps its trailing slash, which
// the check forbids with `trailingSlash: "never"`.
const unchecked = new Set([`${prefix}/app/`, `${prefix}/`]);
// The icon of the application is the logo and the favicon of the site; it is used from where it is.
const icon = fileURLToPath(new URL("../src/favicon.svg", import.meta.url));
// The picture of a shared link is the social preview of the repository, used from where it is;
// crawlers take an absolute address only.
const socialPreview = fileURLToPath(new URL("../.github/social-preview.png", import.meta.url));
const SOCIAL_IMAGE = `https://gravionlabs.github.io${prefix}/social-preview.png`;

/**
 * The home of the guide is written to `guide.html`, but its published address is `/guide/` (the folder
 * of the other pages of the guide), so the file is moved there. GitHub Pages redirects `/guide`, which
 * the links of the site use, to it. Listed before Starlight, so that the file is in place when the
 * search index is made.
 */
const guideIndex = {
  name: "agentlens-guide-index",
  hooks: {
    "astro:build:done": ({ dir }) => {
      mkdirSync(new URL("guide/", dir), { recursive: true });
      renameSync(new URL("guide.html", dir), new URL("guide/index.html", dir));
    },
  },
};

/** Serves the icon as `favicon.svg`, in the dev server and in the built site. */
const favicon = {
  name: "agentlens-favicon",
  hooks: {
    "astro:server:setup": ({ server }) => {
      server.middlewares.use("/favicon.svg", (_request, response) => {
        response.setHeader("content-type", "image/svg+xml");
        response.end(readFileSync(icon));
      });
    },
    "astro:build:done": ({ dir }) => copyFileSync(icon, new URL("favicon.svg", dir)),
  },
};

/** Puts the social preview into the built site as `social-preview.png`. */
const socialImage = {
  name: "agentlens-social-image",
  hooks: {
    "astro:build:done": ({ dir }) =>
      copyFileSync(socialPreview, new URL("social-preview.png", dir)),
  },
};

export default defineConfig({
  base,
  // Outside `site/`, which has no `package.json` of its own.
  cacheDir: "../node_modules/.astro",
  vite: { cacheDir: "../node_modules/.vite-site" },
  // The addresses of the pages have no trailing slash: `guide/download.html` is `/guide/download`,
  // and `guide/index.html` is `/guide/`. Not `format: "file"`: with it Starlight writes `.html` into
  // every link.
  build: { format: "preserve" },
  trailingSlash: "never",
  markdown: {
    // Astro 7 defaults to Sätteri; remark plugins need the unified processor.
    processor: unified({ remarkPlugins: [[remarkRepoLinks, { repoRoot, base }]] }),
  },
  integrations: [
    guideIndex,
    starlight({
      title: "AgentLens",
      description:
        "See what your coding agents cost in tokens: skills, context, tools and instruction files, measured where the client reports it and estimated where it does not.",
      favicon: "/favicon.svg",
      // Starlight writes `twitter:card` (`summary_large_image`) by itself, but names no picture.
      head: [
        { tag: "meta", attrs: { property: "og:image", content: SOCIAL_IMAGE } },
        { tag: "meta", attrs: { name: "twitter:image", content: SOCIAL_IMAGE } },
      ],
      customCss: ["./src/styles/screenshots.css"],
      social: [{ icon: "github", label: "GitHub", href: REPO_URL }],
      editLink: { baseUrl: `${REPO_URL}/edit/main/docs/` },
      sidebar: sidebarOf(readme),
      plugins: [
        helixStarlight({
          logo: "../src/favicon.svg",
          nav: [
            { text: "Guide", link: "/guide" },
            { text: "Download", link: "/guide/download" },
            // Not a page of this site: the workflow adds the application next to it.
            { text: "Try the app", link: "/app/" },
            { text: "GitHub", link: REPO_URL },
          ],
          footer: "Released under the MIT or Apache-2.0 license.",
        }),
        // A link that leads nowhere fails the build. The `localhost` addresses are examples of a
        // local run.
        starlightLinksValidator({
          exclude: ({ link }) => unchecked.has(link),
          errorOnLocalLinks: false,
        }),
      ],
    }),
    favicon,
    socialImage,
  ],
});
