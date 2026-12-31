// @vitest-environment jsdom
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { TestBed } from "@angular/core/testing";
import { By } from "@angular/platform-browser";
import { HxDateTimeRangePicker, HxSelect } from "@gravionlabs/helix-ui";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { FiltersService } from "../core/filters.service";
import { Ipc } from "../core/ipc";
import { FilterBar } from "./filter-bar";

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
beforeEach(() => localStorage.clear());
afterEach(() => {
  TestBed.resetTestingModule();
  document.querySelectorAll(".cdk-overlay-container").forEach((e) => e.remove());
});

const calls: Record<string, unknown>[] = [];
let roleRows: { role: string }[] = [{ role: "main" }, { role: "explore" }];

async function render() {
  calls.length = 0;
  TestBed.configureTestingModule({
    providers: [
      {
        provide: Ipc,
        useValue: {
          invoke: async (_c: string, args: Record<string, unknown>) => {
            calls.push(args);
            return { data: { roles: roleRows } };
          },
        },
      },
    ],
  });
  const fixture = TestBed.createComponent(FilterBar);
  fixture.detectChanges();
  await fixture.whenStable();
  return {
    fixture,
    el: fixture.nativeElement as HTMLElement,
    filters: TestBed.inject(FiltersService),
  };
}

const overlay = () => document.querySelector(".cdk-overlay-container") as HTMLElement;

describe("FilterBar", () => {
  it("labels each control and shows the current period", async () => {
    const { el } = await render();
    const period = el.querySelector<HTMLElement>("#filter-period")!;
    expect(el.querySelector('label[for="filter-period"]')!.textContent).toContain("Period");
    expect(period.getAttribute("role")).toBe("combobox");
    expect(period.textContent).toContain("Last 30 days");
    expect(el.querySelector('label[for="filter-sources"]')!.textContent).toContain("Sources");
  });

  it("sets the period from the listbox", async () => {
    const { fixture, el, filters } = await render();
    el.querySelector<HTMLElement>("#filter-period")!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    const option = [...overlay().querySelectorAll<HTMLElement>('[role="option"]')].find((o) =>
      o.textContent!.includes("Last 7 days"),
    )!;
    option.click();
    fixture.detectChanges();
    expect(filters.since()).toBe("7d");
  });

  it("selects and clears sources through the multi-select", async () => {
    const { fixture, el, filters } = await render();
    el.querySelector<HTMLElement>("#filter-sources")!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    const options = overlay().querySelectorAll<HTMLElement>('[role="option"]');
    expect(options).toHaveLength(4);
    [...options].find((o) => o.textContent!.includes("OpenCode"))!.click();
    fixture.detectChanges();
    expect(filters.sources()).toEqual(["opencode"]);
    [...options].find((o) => o.textContent!.includes("OpenCode"))!.click();
    fixture.detectChanges();
    expect(filters.sources()).toEqual([]);
  });

  it("has a switch for the previous period, off by default, remembered with the filters", async () => {
    const { fixture, el, filters } = await render();
    const toggle = el.querySelector<HTMLInputElement>("#filter-compare")!;
    expect(el.querySelector('label[for="filter-compare"]')!.textContent).toContain(
      "vs. previous period",
    );
    expect(toggle.checked).toBe(false);
    toggle.click();
    fixture.detectChanges();
    expect(filters.compare()).toBe(true);
    expect(JSON.parse(localStorage.getItem("agentlens.filters")!).compare).toBe(true);
  });

  it("keeps the project text input wired to the service", async () => {
    const { el, filters } = await render();
    const input = el.querySelector<HTMLInputElement>("#filter-project")!;
    expect(el.querySelector('label[for="filter-project"]')!.textContent).toContain("Project");
    expect(input.hasAttribute("hx-input")).toBe(true);
    input.value = "/work/demo";
    input.dispatchEvent(new Event("change"));
    expect(filters.project()).toBe("/work/demo");
  });

  it("gives the project field the wide slot and every control the small size", async () => {
    const { el } = await render();
    const project = el.querySelector<HTMLElement>("#filter-project")!;
    expect(project.closest(".field")!.classList.contains("project")).toBe(true);
    expect(project.getAttribute("placeholder")).toBe("Directory, or empty for all");
    expect(project.classList.contains("hx-input-sm")).toBe(true);
  });

  it("shows no custom inputs for a preset", async () => {
    const { el } = await render();
    expect(el.querySelector("hx-date-time-range-picker")).toBeNull();
    expect(el.querySelector("#filter-last")).toBeNull();
  });

  async function chooseCustom(ctx: Awaited<ReturnType<typeof render>>) {
    ctx.el.querySelector<HTMLElement>("#filter-period")!.click();
    ctx.fixture.detectChanges();
    await ctx.fixture.whenStable();
    [...overlay().querySelectorAll<HTMLElement>('[role="option"]')]
      .find((o) => o.textContent!.includes("Custom"))!
      .click();
    ctx.fixture.detectChanges();
    await ctx.fixture.whenStable();
  }

  it("opens the number input and the date range with Custom and keeps the filter", async () => {
    const ctx = await render();
    await chooseCustom(ctx);
    expect(ctx.el.querySelector("#filter-last")).not.toBeNull();
    expect(ctx.el.querySelector("hx-date-time-range-picker")).not.toBeNull();
    expect(ctx.filters.since()).toBe("30d");
  });

  it("applies a valid last N on Enter or on leaving and shows an error for zero without sending it", async () => {
    const ctx = await render();
    await chooseCustom(ctx);
    const input = ctx.el.querySelector<HTMLInputElement>("#filter-last")!;
    const type = (text: string) => {
      input.value = text;
      input.dispatchEvent(new Event("input"));
      ctx.fixture.detectChanges();
    };
    const leave = () => {
      input.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      ctx.fixture.detectChanges();
    };
    // Leaving the untouched field does not set a filter.
    leave();
    expect(ctx.filters.last()).toBeNull();
    // Typing alone does not apply: the digits of a longer number would each load.
    type("1");
    type("14");
    expect(ctx.filters.last()).toBeNull();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(ctx.filters.last()).toEqual({ last: 14, unit: "d" });
    type("6");
    leave();
    expect(ctx.filters.last()).toEqual({ last: 6, unit: "d" });
    type("0");
    leave();
    expect(ctx.el.querySelector('[role="alert"]')!.textContent).toContain("greater than zero");
    expect(ctx.filters.last()).toEqual({ last: 6, unit: "d" });
  });

  it("shows an error when the end is before the start and keeps the last valid range", async () => {
    const ctx = await render();
    await chooseCustom(ctx);
    const picker = ctx.fixture.debugElement.query(By.directive(HxDateTimeRangePicker))
      .componentInstance as HxDateTimeRangePicker;
    picker.value.set({
      from: new Date("2026-10-01T00:00:00Z"),
      to: new Date("2026-10-08T00:00:00Z"),
    });
    ctx.fixture.detectChanges();
    expect(ctx.filters.range()).toEqual({
      from: "2026-10-01T00:00:00.000Z",
      to: "2026-10-08T00:00:00.000Z",
    });
    picker.value.set({
      from: new Date("2026-10-09T00:00:00Z"),
      to: new Date("2026-10-02T00:00:00Z"),
    });
    ctx.fixture.detectChanges();
    expect(ctx.el.querySelector('[role="alert"]')!.textContent).toContain("after the start");
    expect(ctx.filters.range()!.from).toBe("2026-10-01T00:00:00.000Z");
  });

  it("selects several sources and clears them with the clear button", async () => {
    const { fixture, el, filters } = await render();
    el.querySelector<HTMLElement>("#filter-sources")!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    for (const name of ["OpenCode", "Copilot CLI"]) {
      [...overlay().querySelectorAll<HTMLElement>('[role="option"]')]
        .find((o) => o.textContent!.includes(name))!
        .click();
      fixture.detectChanges();
    }
    expect(filters.sources()).toHaveLength(2);
    expect(filters.sources()).toContain("opencode");
    const clear = el.querySelector<HTMLElement>("hx-multi-select [aria-label*='lear' i]");
    expect(clear).not.toBeNull();
    clear!.click();
    fixture.detectChanges();
    expect(filters.sources()).toEqual([]);
  });

  it("ignores a cleared or non-string period but accepts the empty All time value", async () => {
    const { fixture, filters } = await render();
    const select = fixture.debugElement.query(By.directive(HxSelect)).componentInstance as HxSelect;
    filters.setSince("7d");
    select.value.set(null as never);
    select.value.set(undefined as never);
    expect(filters.since()).toBe("7d");
    select.value.set("");
    expect(filters.since()).toBe("");
  });

  it("lists the roles of the period and passes the chosen ones to the filters", async () => {
    roleRows = [{ role: "main" }, { role: "explore" }];
    const { fixture, el, filters } = await render();
    expect(el.querySelector('label[for="filter-roles"]')!.textContent).toContain("Roles");
    el.querySelector<HTMLElement>("#filter-roles")!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    const options = [...overlay().querySelectorAll<HTMLElement>('[role="option"]')];
    expect(options.map((o) => o.textContent!.trim())).toEqual(["main", "explore"]);
    options[1].click();
    fixture.detectChanges();
    expect(filters.roles()).toEqual(["explore"]);
    expect(filters.payload().roles).toEqual(["explore"]);
    // The options come from the period without the role filter itself.
    await fixture.whenStable();
    expect(calls.every((c) => (c["filters"] as { roles: string[] }).roles.length === 0)).toBe(true);
    const clear = [...el.querySelectorAll<HTMLElement>("hx-multi-select [aria-label*='lear' i]")];
    clear[clear.length - 1].click();
    fixture.detectChanges();
    expect(filters.payload().roles).toEqual([]);
  });

  it("collapses at narrow widths: a container query frees the minimum widths", async () => {
    const { fixture, el } = await render();
    // jsdom has no layout; the rules live in the component styles, so check them there.
    const css = [...document.querySelectorAll("style")].map((s) => s.textContent).join("\n");
    expect(css).toMatch(/container-type:\s*inline-size/);
    expect(css).toMatch(/@container \(max-width: 70rem\)[\s\S]*min-width:\s*0/);
    // The query measures the bar, not the window: it must not release the directory field's
    // 16rem minimum, or its placeholder clips at a 1280 px window.
    const query = css.slice(css.indexOf("@container (max-width: 70rem)"));
    const block = query.slice(0, query.indexOf("}") + 1);
    expect(block).toMatch(/\.field(\[[^\]]*\])?:not\(\.project\)/);
    expect(block).not.toMatch(/\.field\.project/);
    // The switch keeps its text for assistive technology when it is visually hidden.
    expect(el.querySelector(".compare-text")!.textContent).toContain("vs. previous period");
    fixture.destroy();
  });

  it("hides the role select when the period has no runs", async () => {
    roleRows = [];
    const { el } = await render();
    expect(el.querySelector("#filter-roles")).toBeNull();
  });
});
