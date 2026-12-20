import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { parseArgs, THEMES } from "../../scripts/screenshots.mjs";
import { VIEWS } from "../../scripts/screenshots/views.mjs";
import { PAGE_PATTERN } from "../src/lib/pages.mts";

const repo = resolve(__dirname, "../..");
const folder = join(repo, "site/public/screenshots");
const excluded = PAGE_PATTERN.filter((p) => p.startsWith("!")).map((p) => p.slice(1));
const docs = readdirSync(join(repo, "docs"), { recursive: true, encoding: "utf8" })
  .map((file) => file.replaceAll("\\", "/"))
  .filter((file) => file.endsWith(".md"))
  .filter((file) => !excluded.some((p) => file === p || file.startsWith(p.replace("**", ""))))
  .map((file) => `docs/${file}`);
const pages = ["README.md", ...docs];

/** The screenshots a file names, as paths in the repository. */
function pictures(page: string): string[] {
  const text = readFileSync(join(repo, page), "utf8");
  return [...text.matchAll(/(?:\]\(|src="|srcset=")([^)"\s#]*screenshots\/[^)"\s#]+\.png)/g)].map(
    (m) => relative(repo, resolve(repo, dirname(page), m[1])).replaceAll("\\", "/"),
  );
}

describe("screenshots of the README and the site", () => {
  it("are shown by the home page, the guide and the README", () => {
    expect(pictures("docs/index.md").length).toBeGreaterThan(0);
    expect(pictures("docs/guide/application.md").length).toBeGreaterThan(0);
    expect(pictures("README.md").length).toBeGreaterThan(0);
  });

  it.each(pages)("%s names only pictures that exist, each in light and dark", (page) => {
    const named = pictures(page);
    expect(named.filter((file) => !existsSync(join(repo, file)))).toEqual([]);
    for (const file of named) {
      expect(file).toMatch(/^site\/public\/screenshots\/.+-(light|dark)\.png$/);
      const other = file.endsWith("-light.png")
        ? file.replace(/-light\.png$/, "-dark.png")
        : file.replace(/-dark\.png$/, "-light.png");
      expect(named).toContain(other);
    }
  });

  it("has a committed picture of every view in every theme, and no other", () => {
    const names = VIEWS.flatMap((v) => THEMES.map((theme) => `${v.name}-${theme}.png`));
    expect(readdirSync(folder).sort()).toEqual(names.sort());
  });
});

describe("the arguments of `pnpm screenshots`", () => {
  it("takes every view into site/public/screenshots without arguments", () => {
    const { out, views } = parseArgs([]);
    expect(out).toBe(resolve("site/public/screenshots"));
    expect(views.map((v) => v.name)).toEqual(["overview", "cost", "skills", "context"]);
  });

  it("takes the named views and the folder of --out", () => {
    const { out, views } = parseArgs(["skills", "--out", "shots"]);
    expect(out).toBe(resolve("shots"));
    expect(views.map((v) => v.name)).toEqual(["skills"]);
  });

  it("refuses an unknown name and --out without a folder", () => {
    expect(() => parseArgs(["nope"])).toThrow(/unknown view: nope/);
    expect(() => parseArgs(["--out"])).toThrow(/--out needs a folder/);
  });
});
