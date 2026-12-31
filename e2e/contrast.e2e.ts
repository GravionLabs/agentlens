import AxeBuilder from "@axe-core/playwright";
import { measureControlContrast } from "@gravionlabs/helix-lint/contrast";
import { expect, type Page, test } from "@playwright/test";
import { contextOptions, openView, THEMES } from "../scripts/screenshots/app.mjs";
import { VIEWS } from "../scripts/screenshots/views.mjs";
import { type Baseline, compare, elementKey, invalidEntries, type Theme } from "./baseline";
import baseline from "./baseline.json" with { type: "json" };

// Every view of `scripts/screenshots/views.mjs`, and states that only show after an action, in the
// light and the dark theme: axe-core (WCAG 2.2 A and AA, so the contrast of text) and the check of
// Helix for the contrast of controls (WCAG 1.4.11). What stays is in `baseline.json`.

interface Screen {
  name: string;
  /** The view of `views.mjs` it starts from. */
  view: string;
  /**
   * As in the installed application: the demo shows sample data, where exporting is off. The
   * `?backend=` of the development backend turns that off; the demo build still answers every
   * command itself.
   */
  installed?: boolean;
  enter?: (page: Page) => Promise<void>;
}

async function openCustomPeriod(page: Page): Promise<void> {
  await page.getByRole("combobox", { name: "Period" }).click();
  await page.getByRole("option", { name: "Custom…" }).click();
  await expect(page.locator("#filter-last")).toBeVisible();
}

const SCREENS: Screen[] = [
  ...VIEWS.map((v) => ({ name: v.name, view: v.name })),
  {
    name: "cost form with an error",
    view: "cost",
    enter: async (page) => {
      await page.getByRole("button", { name: "Compare", exact: true }).click();
      await expect(page.getByText("Enter a model id prefix.")).toBeVisible();
    },
  },
  {
    name: "custom period",
    view: "cost",
    enter: openCustomPeriod,
  },
  {
    name: "open dialog",
    view: "cost",
    enter: async (page) => {
      await openCustomPeriod(page);
      await page.locator("#filter-window").click();
      await expect(page.getByRole("dialog")).toBeVisible();
    },
  },
  {
    name: "open menu",
    installed: true,
    view: "cost",
    enter: async (page) => {
      await page.getByRole("button", { name: /^Export/ }).click();
      await expect(page.getByRole("menu", { name: "Export" })).toBeVisible();
    },
  },
];

/** The findings of the page by their key. */
async function scan(page: Page): Promise<Map<string, string[]>> {
  const found = new Map<string, string[]>();
  const add = (key: string, detail: string) => found.set(key, [...(found.get(key) ?? []), detail]);

  const { failed, notMeasured } = await page.evaluate(measureControlContrast);
  for (const { selector, color, surface, ratio } of failed)
    add(`control ${elementKey(selector)}`, `${selector}: ${color} on ${surface}, ${ratio}:1`);
  for (const { selector, reason } of notMeasured)
    add(`not-measured ${elementKey(selector)}`, `${selector}: ${reason}`);

  const { violations } = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  for (const { id, nodes } of violations) {
    for (const { target, failureSummary } of nodes) {
      const selector = target.join(" ");
      add(`axe ${id} ${elementKey(selector)}`, `${selector}: ${failureSummary}`);
    }
  }
  return found;
}

test("every entry of the baseline has a reason and names a screen", () => {
  const screens = SCREENS.map((s) => s.name);
  expect(invalidEntries(baseline as unknown as Baseline, screens)).toEqual([]);
});

for (const { name, view, installed, enter } of SCREENS) {
  for (const theme of THEMES as Theme[]) {
    test(`${name}, ${theme}`, async ({ browser }) => {
      const context = await browser.newContext(contextOptions(theme));
      try {
        const page = await context.newPage();
        const found = VIEWS.find((v) => v.name === view)!;
        const route = installed ? found.route.replace("/#", "/?backend=demo#") : found.route;
        await openView(page, process.env["E2E_URL"]!, { ...found, route });
        if (enter) await enter(page);
        // The pointer of the last click must not hover what is measured.
        await page.mouse.move(0, 0);
        await page.waitForTimeout(300);
        expect(compare(name, theme, await scan(page), baseline as unknown as Baseline)).toEqual([]);
      } finally {
        await context.close();
      }
    });
  }
}
