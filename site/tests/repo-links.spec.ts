import { describe, expect, it } from "vitest";
import {
  isSitePage,
  remarkRepoLinks,
  repoLink,
  siteImage,
  siteLink,
  type MarkdownNode,
  type RepoFiles,
} from "../src/lib/repo-links.mts";

const present = new Map<string, "file" | "directory">([
  ["crates/agentlens-core/src/lib.rs", "file"],
  ["docs/adr/0003-desktop-app.md", "file"],
  ["docs/telemetry.md", "file"],
  ["docs/guide/modelling.md", "file"],
  ["crates/agentlens-core/tests/fixtures", "directory"],
]);
const files: RepoFiles = { kind: (p) => present.get(p) ?? null };
const repo = "https://github.com/GravionLabs/agentlens";

describe("repoLink", () => {
  it("leaves pages of the site, anchors, other sites and addresses of the site alone", () => {
    expect(repoLink("../telemetry.md#a", "guide/index.md", files)).toBe("../telemetry.md#a");
    expect(repoLink("modelling.md", "guide/index.md", files)).toBe("modelling.md");
    expect(repoLink("#top", "guide/index.md", files)).toBe("#top");
    expect(repoLink("https://example.com/x", "guide/index.md", files)).toBe(
      "https://example.com/x",
    );
    expect(repoLink("/app/", "guide/index.md", files)).toBe("/app/");
  });

  it("sends files and folders of the repository to GitHub", () => {
    expect(repoLink("../../crates/agentlens-core/src/lib.rs#L3", "guide/index.md", files)).toBe(
      `${repo}/blob/main/crates/agentlens-core/src/lib.rs#L3`,
    );
    expect(repoLink("../adr/0003-desktop-app.md", "guide/index.md", files)).toBe(
      `${repo}/blob/main/docs/adr/0003-desktop-app.md`,
    );
    expect(repoLink("../../crates/agentlens-core/tests/fixtures/", "guide/index.md", files)).toBe(
      `${repo}/tree/main/crates/agentlens-core/tests/fixtures`,
    );
  });

  it("counts the spikes as pages", () => {
    expect(isSitePage("docs/spikes/helix-chart-spike.md")).toBe(true);
    expect(isSitePage("docs/adr/0003-desktop-app.md")).toBe(false);
  });

  it("leaves a link to nothing alone, so the dead-link check can fail the build", () => {
    expect(repoLink("missing.md", "guide/index.md", files)).toBe("missing.md");
    expect(repoLink("../../../outside.md", "guide/index.md", files)).toBe("../../../outside.md");
  });
});

describe("siteLink", () => {
  const link = (href: string, page = "guide/index.md") =>
    siteLink(href, page, files, "/agentlens/");

  it("turns a link to a page into its route below the base", () => {
    expect(link("modelling.md#a")).toBe("/agentlens/guide/modelling#a");
    expect(link("../telemetry.md", "guide/download.md")).toBe("/agentlens/telemetry");
    expect(link("README.md", "guide/download.md")).toBe("/agentlens/guide");
    expect(link("guide/sources.md", "telemetry.md")).toBe("/agentlens/guide/sources");
    expect(link("spikes/helix-chart-spike.md", "updater.md")).toBe(
      "/agentlens/spikes/helix-chart-spike",
    );
    expect(siteLink("modelling.md", "guide/index.md", files, "/")).toBe("/guide/modelling");
  });

  it("puts the base in front of a root link, once", () => {
    expect(link("/app/")).toBe("/agentlens/app/");
    expect(link("/agentlens/app/")).toBe("/agentlens/app/");
  });

  it("keeps the links of repoLink and those that lead nowhere", () => {
    expect(link("../adr/0003-desktop-app.md")).toBe(
      `${repo}/blob/main/docs/adr/0003-desktop-app.md`,
    );
    expect(link("#top")).toBe("#top");
    expect(link("https://example.com/x.md")).toBe("https://example.com/x.md");
    expect(link("../nope.md")).toBe("../nope.md");
  });
});

describe("siteImage", () => {
  it("serves a picture of site/public from the root of the site, below the base", () => {
    expect(
      siteImage(
        "../../site/public/screenshots/a-dark.png#gh-dark-mode-only",
        "guide/application.md",
        "/agentlens/",
      ),
    ).toBe("/agentlens/screenshots/a-dark.png#gh-dark-mode-only");
    expect(siteImage("../site/public/screenshots/a.png", "index.md", "/")).toBe(
      "/screenshots/a.png",
    );
  });

  it("leaves other pictures alone", () => {
    expect(siteImage("https://example.com/a.png", "index.md", "/")).toBe(
      "https://example.com/a.png",
    );
    expect(siteImage("../src/favicon.svg", "index.md", "/")).toBe("../src/favicon.svg");
  });
});

describe("remarkRepoLinks", () => {
  const plugin = remarkRepoLinks({ repoRoot: "/repo", base: "/agentlens/", files });

  it("rewrites links and reference targets and drops the title heading", () => {
    const tree: MarkdownNode = {
      type: "root",
      children: [
        { type: "heading", depth: 1 },
        { type: "paragraph", children: [{ type: "link", url: "modelling.md" }] },
        { type: "definition", url: "../adr/0003-desktop-app.md" },
      ],
    };
    plugin(tree, { path: "/repo/docs/guide/download.md" });
    expect(tree.children?.map((node) => node.type)).toEqual(["paragraph", "definition"]);
    expect(tree.children?.[0]?.children?.[0]?.url).toBe("/agentlens/guide/modelling");
    expect(tree.children?.[1]?.url).toBe(`${repo}/blob/main/docs/adr/0003-desktop-app.md`);
  });

  it("gives the link check the address of the page and the hero links with the base", () => {
    const frontmatter: Record<string, unknown> = { hero: { actions: [{ link: "/guide/" }] } };
    plugin({ type: "root" }, { path: "/repo/docs/index.md", data: { astro: { frontmatter } } });
    expect(frontmatter).toEqual({
      slug: "/",
      hero: { actions: [{ link: "/agentlens/guide/" }] },
    });
  });

  it("leaves a file outside docs alone", () => {
    const tree: MarkdownNode = { type: "root", children: [{ type: "heading", depth: 1 }] };
    plugin(tree, { path: "/repo/README.md" });
    expect(tree.children).toHaveLength(1);
  });
});
