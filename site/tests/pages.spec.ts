import { execFile } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { createRequire } from "node:module";
import { promisify } from "node:util";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { pageId, routeOf, titleOf } from "../src/lib/pages.mts";

const repo = resolve(__dirname, "../..");
const astro = join(
  dirname(createRequire(import.meta.url).resolve("astro/package.json")),
  "bin/astro.mjs",
);

/** The pages of the public site: links from outside lead to them, so none may move or vanish. */
const BUILT = [
  "404.html",
  "guide/analyses.html",
  "guide/application.html",
  "guide/budgets.html",
  "guide/compatibility.html",
  "guide/download.html",
  "guide/exact-tokens.html",
  "guide/getting-started.html",
  "guide/glossary.html",
  "guide/index.html",
  "guide/live.html",
  "guide/mcp-server.html",
  "guide/measured-and-estimated.html",
  "guide/privacy.html",
  "guide/raycast.html",
  "guide/reports-and-export.html",
  "guide/sources.html",
  "index.html",
  "release-checklist.html",
  "releasing.html",
  "spikes/helix-chart-spike.html",
  "telemetry.html",
  "updater.html",
];

describe("pages", () => {
  it("has the home of the guide in README.md and no trailing slash on the other pages", () => {
    expect(pageId("guide/README.md")).toBe("guide/index");
    expect(routeOf("guide/README.md")).toBe("/guide/");
    expect(routeOf("index.md")).toBe("/");
    expect(routeOf("guide/download.md")).toBe("/guide/download");
  });

  it("takes the title from the first heading", () => {
    expect(titleOf("<!-- generated -->\n\n# The `scan` command\n\n## Not this")).toBe(
      "The scan command",
    );
    expect(titleOf("## Only a section")).toBeUndefined();
  });
});

describe("the built site", () => {
  const base = "/agentlens/";
  let out = "";

  beforeAll(async () => {
    out = mkdtempSync(join(tmpdir(), "site-"));
    await promisify(execFile)(
      process.execPath,
      [astro, "build", "--root", "site", "--outDir", out],
      { cwd: repo, env: { ...process.env, SITE_BASE: base, NODE_ENV: "production" } },
    );
  }, 180_000);

  afterAll(() => rmSync(out, { recursive: true, force: true }));

  it("has every page at its path", () => {
    const built = readdirSync(out, { recursive: true, encoding: "utf8" })
      .filter((file) => file.endsWith(".html") && !file.startsWith("pagefind"))
      .map((file) => relative(out, join(out, file)).replaceAll("\\", "/"))
      .sort();
    const fix =
      "add a new page to BUILT in site/tests/pages.spec.ts; a page that moved or vanished breaks links from outside";
    expect(built, fix).toEqual(BUILT);
  });

  it("names the social preview as the picture of a shared link", () => {
    const image = "https://gravionlabs.github.io/agentlens/social-preview.png";
    for (const file of ["index.html", "guide/download.html"]) {
      const page = readFileSync(join(out, file), "utf8");
      expect(page, file).toContain(`<meta property="og:image" content="${image}"`);
      expect(page, file).toContain(`<meta name="twitter:image" content="${image}"`);
      expect(page, file).toContain('<meta name="twitter:card" content="summary_large_image"');
    }
    expect(existsSync(join(out, "social-preview.png"))).toBe(true);
  });

  it("links to pages without `.html`, under the base, with the edit link into docs/", () => {
    const page = readFileSync(join(out, "guide/download.html"), "utf8");
    expect(page).toContain(`href="${base}guide/getting-started"`);
    expect(page).not.toMatch(/href="\/agentlens\/[^"]*\.html/);
    expect(page).toContain(
      "https://github.com/GravionLabs/agentlens/edit/main/docs/guide/download.md",
    );
  });
});
