import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(path, "utf8");
const theme = read("src/helix-theme.css");
const styles = read("src/styles.css");
const chart = read("src/styles/chart-colors.css");
const base = read("src/styles/base.css");

/** The global style sheets the build loads, in order (`angular.json`). */
const loaded: string[] = JSON.parse(read("angular.json")).projects.agentlens.architect.build.options
  .styles;
/** The style sheets of the libraries: they define the tokens the app may read and override. */
const library = loaded
  .filter((path) => path.startsWith("node_modules/"))
  .map(read)
  .join("\n");

/** The global style sheets and the TypeScript of the app (the component styles are inline). */
const sources = [
  "src/styles.css",
  "src/helix-theme.css",
  "src/styles/base.css",
  ...readdirSync("src/app", { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".ts") && !file.endsWith(".spec.ts"))
    .map((file) => `src/app/${file}`),
];

const withoutComments = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, "");
const declared = (css: string) => new Set([...css.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1]));
const used = (css: string) => [...css.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]);
/** The sources with a match of `pattern`, with the matches. */
const findings = (pattern: RegExp) =>
  sources.flatMap((file) =>
    [...withoutComments(read(file)).matchAll(pattern)].map((m) => `${file}: ${m[0]}`),
  );

describe("helix theme", () => {
  it("loads helix-ui, the base sheet, the styles and workbench of helix-app, then the app's sheets", () => {
    const at = (path: string) => loaded.indexOf(path);
    const ui = at("node_modules/@gravionlabs/helix-ui/styles.css");
    const app = at("node_modules/@gravionlabs/helix-app/styles.css");
    const frame = at("node_modules/@gravionlabs/helix-app/workbench.css");
    expect(at("node_modules/@gravionlabs/helix-ui/tokens.css")).toBeGreaterThanOrEqual(0);
    expect(ui).toBeGreaterThanOrEqual(0);
    expect(at("src/styles/base.css")).toBeGreaterThan(ui);
    expect(app).toBeGreaterThan(at("src/styles/base.css"));
    expect(frame).toBeGreaterThan(app);
    expect(at("src/styles.css")).toBeGreaterThan(frame);
    expect(loaded.at(-1)).toBe("src/helix-theme.css");
  });

  it("has no helix-shell, and every Helix package and the Tauri plugin on one version", () => {
    const manifest = JSON.parse(read("package.json"));
    const all: Record<string, string> = { ...manifest.dependencies, ...manifest.devDependencies };
    expect(Object.keys(all)).not.toContain("@gravionlabs/helix-shell");
    expect(Object.keys(all)).not.toContain("@ngrx/signals");
    // helix-starlight belongs to the documentation site and is pinned on its own (docs/agents-md-refs/docs-site.md).
    const versions = Object.entries(all)
      .filter(([name]) => /^@gravionlabs\/helix-(?!starlight)/.test(name))
      .map(([, version]) => version);
    const together =
      "raise all @gravionlabs/helix-* packages (not helix-starlight) and the tag of tauri-plugin-helix " +
      "in src-tauri/Cargo.toml together, to one exact version";
    expect(versions.length, together).toBe(4);
    expect(new Set(versions).size, together).toBe(1);
    expect(read("src-tauri/Cargo.toml"), together).toContain(`tag = "v${versions[0]}"`);
    expect(loaded.join()).not.toContain("helix-shell");
    expect(findings(/@gravionlabs\/helix-(?:shell|app\/frame)/g)).toEqual([]);
  });

  it("keeps what the views took from the stylesheet of helix-shell", () => {
    const rules = withoutComments(base);
    // Below the components of Helix, as the reset of that sheet was.
    expect(rules).toContain("@layer theme, base, components, utilities;");
    expect(rules).toMatch(/@layer base \{[\s\S]*box-sizing: border-box;\s+margin: 0;/);
    expect(rules).toMatch(/\n {2}button,\n[^{]*\{\s+font: inherit;/);
    expect(rules).toMatch(/\na \{\s+text-decoration: none;/);
    expect(rules).toMatch(/\np \{\s+margin: 0 0 1rem;/);
    expect(rules).toMatch(/\n\.card \{[^}]*background: var\(--h-surface-card\);/);
  });

  it("keeps the size of a view title over the app's h2 rule", () => {
    expect(read("src/app/ui/page-header.ts")).toMatch(
      /\.hx-page-header-title \{\s+margin: 0;\s+font-size: var\(--h-font-size-2xl\);/,
    );
  });

  it("overrides only tokens that helix or the base sheet define (a typo would do nothing)", () => {
    const known = new Set([...declared(library), ...declared(base)]);
    expect([...declared(theme)].filter((name) => !known.has(name))).toEqual([]);
  });

  it("keeps the helix palette: it overrides shape and type only", () => {
    expect([...declared(theme)].sort()).toEqual([
      "--h-border-radius-md",
      "--h-form-field-shadow",
      "--helix-font-sans",
    ]);
  });

  it("reads only tokens that helix or the chart series define", () => {
    // helix-app writes `--hx-font-family` on <html> at runtime, when a UI font is chosen.
    const own = [...declared(chart), ...declared(base)];
    const known = new Set([...declared(library), ...own, "--hx-font-family"]);
    const unknown = sources.flatMap((file) =>
      used(read(file))
        .filter((name) => !known.has(name))
        .map((name) => `${file}: ${name}`),
    );
    expect(unknown).toEqual([]);
  });

  it("defines every chart series for light and dark", () => {
    const [light, dark] = withoutComments(chart).split(":root.app-dark");
    expect(declared(light).size).toBe(4);
    expect(declared(dark)).toEqual(declared(light));
  });

  it("has no literal colors outside the chart series", () => {
    expect(findings(/#(?:[\da-f]{8}|[\da-f]{6}|[\da-f]{3,4})\b|\b(?:rgb|hsl)a?\(/gi)).toEqual([]);
  });

  it("takes every font size from the type scale", () => {
    // The one size between two steps of the scale: see scripts/lint/helix-allow.json.
    expect(findings(/font-size:(?!\s*var\(--h-font-size-)[^;]*;/g)).toEqual([
      "src/styles/base.css: font-size: 1.75rem;",
    ]);
    expect(findings(/(?<![\w-])font:[^;]*\d(?:px|rem)[^;]*;/g)).toEqual([]);
  });

  it("leaves the look of the controls to helix", () => {
    const selectors = [...withoutComments(styles).matchAll(/[^{}]+(?=\{)/g)].map((m) => m[0]);
    const controls = /(?<![\w.#-])(?:button|input|select)(?![\w-])|\.btn(?![a-z])/;
    expect(selectors.filter((selector) => controls.test(selector))).toEqual([]);
  });
});
