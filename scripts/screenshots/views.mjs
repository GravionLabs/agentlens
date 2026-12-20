// The views of the screenshots: what the app shows before each picture. `scripts/screenshots.mjs`
// runs them in light and dark against the demo backend (`src/app/demo/`). A view waits for what a
// user sees (a heading, a row), so a renamed label fails the run instead of shooting the wrong screen.

/** The instant the clock is fixed to; the "now" of the demo (`DEMO_NOW` in `src/app/demo/data.ts`). */
export const TIME = "2026-10-01T12:00:00Z";

/** The window of every picture. */
export const VIEWPORT = { width: 1280, height: 800 };

/** Opens `route` and waits for the title of the view and the first row of its table or cards. */
function view(name, route, title, content) {
  return {
    name,
    route,
    async run(page) {
      await page.getByRole("heading", { name: title, exact: true }).waitFor();
      await content(page).first().waitFor();
      await page
        .getByRole("progressbar", { name: "Reading sessions" })
        .waitFor({ state: "hidden" });
    },
  };
}

const rows = (page) => page.locator("tbody tr");

export const VIEWS = [
  view("overview", "/#/overview", "Sources", (page) => page.getByText("Claude Code")),
  view("cost", "/#/cost", "Cost", rows),
  view("skills", "/#/skills", "Skills", rows),
  view("context", "/#/context", "Context", rows),
];
