// The start of the app with the demo backend, shared by the pictures (`scripts/screenshots.mjs`) and the
// browser check (`e2e/`): the dev server of the demo, the settings of the page and how a view is opened.
import { spawn } from "node:child_process";
import { TIME, VIEWPORT } from "./views.mjs";

export const THEMES = ["light", "dark"];

/** A fixed window, time zone and locale and no animation, so two runs show the same page. */
export function contextOptions(theme) {
  return {
    colorScheme: theme,
    viewport: VIEWPORT,
    deviceScaleFactor: 1,
    reducedMotion: "reduce",
    locale: "en-US",
    timezoneId: "UTC",
  };
}

async function reachable(url) {
  try {
    return (await fetch(url)).ok;
  } catch {
    return false;
  }
}

/** Starts the dev server of the demo on `port`; resolves with its URL and a stop function. */
export async function startServer(port) {
  const url = `http://localhost:${port}/`;
  if (await reachable(url)) throw new Error(`port ${port} is in use: stop what answers on ${url}`);
  const windows = process.platform === "win32";
  const child = spawn(
    "pnpm",
    ["exec", "ng", "serve", "--configuration", "demo", "--port", String(port)],
    { stdio: ["ignore", "ignore", "inherit"], detached: !windows, shell: windows },
  );
  let exited = false;
  child.on("exit", () => (exited = true));
  // `pnpm` and the `ng` it started: the process group, `taskkill` on Windows.
  const stop = () => {
    if (exited || !child.pid) return;
    if (windows) spawn("taskkill", ["/pid", String(child.pid), "/T", "/F"]);
    else process.kill(-child.pid, "SIGTERM");
  };
  process.once("SIGINT", () => {
    stop();
    process.exit(130);
  });
  for (let i = 0; i < 900; i++) {
    if (await reachable(url)) return { url, stop };
    if (exited) throw new Error("ng serve exited");
    await new Promise((r) => setTimeout(r, 200));
  }
  stop();
  throw new Error(`ng serve did not answer on ${url}`);
}

/**
 * Opens a view of `views.mjs` with a fixed clock and waits until it is shown. Throws when the demo
 * backend did not answer a command or the page threw.
 */
export async function openView(page, url, view) {
  const errors = [];
  page.on("pageerror", (err) => errors.push(`page error: ${err.message}`));
  await page.clock.setFixedTime(Date.parse(TIME));
  await page.goto(new URL(view.route, url).href);
  await view.run(page);
  // Let the signals settle: the fonts, the first paint of the panels.
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(500);
  const missing = await page.evaluate(() => window.__demoFailures ?? []);
  if (missing.length) throw new Error(`no demo answer for ${[...new Set(missing)].join(", ")}`);
  if (errors.length) throw new Error(errors.join(", "));
}
