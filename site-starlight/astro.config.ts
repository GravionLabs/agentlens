// Spike (GravionLabs/skills#1676): the agentlens docs on Astro Starlight with a VitePress-like theme.
// Throwaway: lives only on the branch spike/1676-starlight and is never merged.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import starlight from "@astrojs/starlight";
import { unified } from "@astrojs/markdown-remark";
import { defineConfig } from "astro/config";
import mermaid from "astro-mermaid";
import { REPO_URL } from "../site/.vitepress/repo-links";
import { sidebarOf } from "../site/.vitepress/sidebar";
import { remarkVitePress } from "./src/remark-vitepress";

const repoRoot = resolve(fileURLToPath(new URL("..", import.meta.url)));
const base = process.env["SITE_BASE"] ?? "/";
const readme = readFileSync(resolve(repoRoot, "docs/guide/README.md"), "utf8");

// The VitePress sidebar, re-used as it is: only the trailing slash of Starlight's routes differs.
const sidebar = sidebarOf(readme).map((group) => ({
  label: group.text,
  items: group.items.map((item) => ({
    label: item.text,
    link: item.link.endsWith("/") ? item.link : `${item.link}/`,
  })),
}));

export default defineConfig({
  base,
  markdown: {
    // Astro 7 defaults to Sätteri; remark plugins need the unified processor.
    processor: unified({ remarkPlugins: [[remarkVitePress, { repoRoot, base }]] }),
  },
  integrations: [
    // Before Starlight, so the ```mermaid fence is not taken by Expressive Code.
    ...(process.env["NO_MERMAID"] ? [] : [mermaid({ theme: "default", autoTheme: true })]),
    starlight({
      title: "AgentLens",
      description:
        "See what your coding agents cost in tokens: skills, context, tools and instruction files, measured where the client reports it and estimated where it does not.",
      logo: { src: "../src/favicon.svg" },
      favicon: "/favicon.svg",
      social: [{ icon: "github", label: "GitHub", href: REPO_URL }],
      editLink: { baseUrl: `${REPO_URL}/edit/main/docs/` },
      sidebar,
      tableOfContents: { minHeadingLevel: 2, maxHeadingLevel: 2 },
      customCss: ["@fontsource-variable/inter", "./src/styles/vitepress.css"],
      components: {
        Hero: "./src/components/Hero.astro",
        SocialIcons: "./src/components/NavAndSocial.astro",
        ThemeSelect: "./src/components/ThemeSwitch.astro",
        Footer: "./src/components/Footer.astro",
      },
      expressiveCode: {
        themes: ["github-dark", "github-light"],
        useStarlightUiThemeColors: false,
        defaultProps: { frame: "none" },
        styleOverrides: {
          borderRadius: "8px",
          borderWidth: "0px",
          codeBackground: "var(--vp-code-block-bg)",
          codeFontFamily: "var(--vp-font-family-mono)",
          codeFontSize: "0.875rem",
          codeLineHeight: "1.7",
          codePaddingBlock: "20px",
          codePaddingInline: "24px",
          frames: { shadowColor: "transparent", frameBoxShadowCssValue: "none" },
        },
      },
    }),
  ],
});
