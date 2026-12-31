// The pictures of the README and the site: `pnpm screenshots [name...] [--out <dir>]` writes
// `<name>-<theme>.png` for the light and the dark theme (default folder `site/public/screenshots`).
// The app runs in headless Chromium with the demo backend instead of Tauri, a fixed clock, time zone
// and locale, no animation and a fixed window, so two runs give the same images. A command the demo
// backend does not answer fails the run with its name; a failed view leaves a picture in
// `tmp/shots/`.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { contextOptions, openView, startServer, THEMES } from "./screenshots/app.mjs";
import { VIEWS } from "./screenshots/views.mjs";

export { THEMES };
const DEFAULT_OUT = "site/public/screenshots";
/** Not the port of `pnpm start`, so a running sample-mode server is never photographed. */
const PORT = 1431;

/** The output folder and the views of the command line; throws on a name or option it does not know. */
export function parseArgs(args) {
  let out = DEFAULT_OUT;
  const names = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--out") {
      out = args[++i];
      if (!out || out.startsWith("--")) throw new Error("--out needs a folder");
    } else if (VIEWS.some((v) => v.name === args[i])) {
      names.push(args[i]);
    } else {
      throw new Error(`unknown view: ${args[i]} (${VIEWS.map((v) => v.name).join(", ")})`);
    }
  }
  const views = names.length ? VIEWS.filter((v) => names.includes(v.name)) : VIEWS;
  return { out: resolve(out), views };
}

/** Runs a `pnpm exec` command to its end. */
function pnpmExec(args) {
  return new Promise((done, fail) => {
    const child = spawn("pnpm", ["exec", ...args], {
      stdio: "inherit",
      shell: process.platform === "win32",
    });
    child.on("error", fail);
    child.on("exit", (code) => (code === 0 ? done() : fail(new Error(`${args[0]}: ${code}`))));
  });
}

/** Takes one picture; resolves with the reason it failed, or null. */
async function shoot(browser, url, view, theme, out) {
  const context = await browser.newContext(contextOptions(theme));
  const page = await context.newPage();
  page.setDefaultTimeout(30_000);
  try {
    await openView(page, url, view);
    const file = join(out, `${view.name}-${theme}.png`);
    await page.screenshot({ path: file, animations: "disabled", caret: "hide" });
    console.log(file);
    return null;
  } catch (err) {
    // What the page showed when the view failed, for a look (git-ignored `tmp/`).
    const missing = await page.evaluate(() => window.__demoFailures ?? []).catch(() => []);
    mkdirSync("tmp/shots", { recursive: true });
    await page.screenshot({ path: `tmp/shots/failed-${view.name}-${theme}.png` }).catch(() => {});
    const unanswered = missing.length ? `no demo answer for ${missing.join(", ")}; ` : "";
    return `${view.name} (${theme}): ${unanswered}${err.message.split("\n").slice(0, 3).join(" ")}`;
  } finally {
    await context.close().catch(() => {});
  }
}

async function main(args) {
  const { out, views } = parseArgs(args);
  const { chromium } = await import("playwright");
  // A no-op when this Playwright version has its Chromium already.
  if (!existsSync(chromium.executablePath())) {
    await pnpmExec(["playwright", "install", "chromium"]);
  }
  mkdirSync(out, { recursive: true });
  const server = await startServer(PORT);
  const failures = [];
  try {
    const browser = await chromium.launch();
    try {
      for (const view of views) {
        for (const theme of THEMES) {
          const failure = await shoot(browser, server.url, view, theme, out);
          if (failure) failures.push(failure);
        }
      }
    } finally {
      await browser.close();
    }
  } finally {
    server.stop();
  }
  if (failures.length) {
    console.error(`\n${failures.length} failed:\n- ${failures.join("\n- ")}`);
    return 1;
  }
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (err) => {
      console.error(err.message);
      process.exit(1);
    },
  );
}
