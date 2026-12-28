// @vitest-environment jsdom
import { NO_ERRORS_SCHEMA } from "@angular/core";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { HxButton, HxMessage, HxProgressBar, HxTag } from "@gravionlabs/helix-ui";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { FiltersService } from "../../core/filters.service";
import { Ipc } from "../../core/ipc";
import type { BudgetUse } from "../../core/types";
import { Budgets, budgetView } from "./budgets";

const use = (over: Partial<BudgetUse> = {}): BudgetUse => ({
  name: "month",
  per: "month",
  amount_usd: 10,
  source: null,
  project: null,
  warn_at_percent: 80,
  since: "2026-10-01T12:00:00Z",
  until: "2026-11-01T12:00:00Z",
  requests: 4,
  measured_usd: 0,
  estimated_usd: 2.5,
  used_percent: 25,
  projected_usd: 8,
  state: "ok",
  unpriced_requests: 0,
  unpriced_models: {},
  premium_requests: 0,
  ai_credits: 0,
  ...over,
});

const texts = (b: BudgetUse) => budgetView(b).cost.map((p) => [p.text, p.estimated]);

describe("budget entry", () => {
  it("shows the window by its first and last day and an estimate with a tilde", () => {
    const v = budgetView(use());
    expect(v.window).toBe("month from 2026-10-01 to 2026-11-01");
    expect(texts(use())).toEqual([["~$2.50", true]]);
    expect([v.amount, v.share, v.bar, v.projection, v.tag, v.notes]).toEqual([
      "$10.00",
      { text: "~25.0%", estimated: true },
      25,
      { text: "~$8.00", estimated: true },
      null,
      [],
    ]);
  });

  it("keeps the measured and the estimated cost apart", () => {
    expect(texts(use({ measured_usd: 2, estimated_usd: 1 }))).toEqual([
      ["$2.00", false],
      ["~$1.00", true],
    ]);
    const measured = use({
      measured_usd: 2,
      estimated_usd: 0,
      used_percent: 20,
    });
    expect(texts(measured)).toEqual([["$2.00", false]]);
    expect(budgetView(measured).share).toEqual({
      text: "20.0%",
      estimated: false,
    });
    expect(texts(use({ requests: 0, estimated_usd: 0, used_percent: 0 }))).toEqual([
      ["$0.00", false],
    ]);
  });

  it("tags warning and exceeded, and stops the bar at full length with the real share", () => {
    expect(budgetView(use({ state: "warning", used_percent: 85 })).tag).toEqual({
      text: "warning",
      severity: "warn",
    });
    const over = budgetView(use({ state: "exceeded", used_percent: 142.5 }));
    expect(over.tag).toEqual({ text: "exceeded", severity: "danger" });
    expect([over.bar, over.share.text]).toEqual([100, "~142.5%"]);
  });

  it("writes n/a, never zero, for an unknown cost and draws no bar", () => {
    const v = budgetView(
      use({
        state: "unknown",
        estimated_usd: 0,
        used_percent: null,
        projected_usd: null,
        unpriced_requests: 4,
        unpriced_models: { "model-x": 4 },
      }),
    );
    expect(v.cost).toEqual([{ text: "n/a", estimated: false }]);
    expect([v.share, v.projection, v.bar, v.tag]).toEqual([
      { text: "n/a", estimated: false },
      { text: "n/a", estimated: false },
      null,
      null,
    ]);
    expect(v.notes).toEqual(["4 unpriced requests, not in the cost: model-x (4)"]);
  });

  it("names premium requests and AI credits", () => {
    expect(budgetView(use({ premium_requests: 1, ai_credits: 0.256 })).notes).toEqual([
      "1 premium request",
      "0.26 AI credits",
    ]);
  });
});

let budgets: BudgetUse[] = [];
let failure = "";
let calls = 0;

class FakeIpc extends Ipc {
  override async invoke<T>(): Promise<T> {
    calls++;
    if (failure) throw failure;
    return {
      schema_version: 2,
      data: { budgets },
      warnings: 0,
      errors: [],
    } as T;
  }
}

describe("Budgets section", () => {
  beforeAll(() => {
    TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
  });
  beforeEach(() => {
    localStorage.clear();
    budgets = [];
    failure = "";
    calls = 0;
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }],
    });
  });
  afterEach(() => TestBed.resetTestingModule());

  async function render() {
    // Signal inputs of app components need the Angular compiler plugin; only helix is rendered.
    TestBed.overrideComponent(Budgets, {
      set: {
        imports: [HxButton, HxMessage, HxProgressBar, HxTag],
        schemas: [NO_ERRORS_SCHEMA],
      },
    });
    const fixture = TestBed.createComponent(Budgets);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  }

  const text = (el: Element) => el.textContent!.replace(/\s+/g, " ").trim();

  it("shows one entry per budget with its bar, and the tag of one that is exceeded", async () => {
    budgets = [
      use({ name: "webshop", measured_usd: 1 }),
      use({ name: "all", state: "exceeded", used_percent: 120 }),
      use({
        name: "none",
        state: "unknown",
        used_percent: null,
        projected_usd: null,
      }),
    ];
    const { el } = await render();
    const entries = [...el.querySelectorAll("li")];
    expect(entries).toHaveLength(3);
    expect(text(entries[0])).toContain("$1.00 + ~$2.50 of $10.00");
    expect(entries[0].querySelector("hx-tag")).toBeNull();
    expect(text(entries[1].querySelector("hx-tag")!)).toBe("exceeded");
    expect(text(entries[1])).toContain("Used: ~120.0%");
    expect(entries.map((e) => e.querySelector("hx-progress-bar") !== null)).toEqual([
      true,
      true,
      false,
    ]);
    // The bar carries no number of its own: above 100 % it would contradict the real share.
    expect(entries[1].querySelector("hx-progress-bar")!.textContent!.trim()).toBe("");
    expect(text(entries[2])).toContain("Used: n/a Projected at the end: n/a");
    expect(text(el)).toContain("do not apply to budgets");
  });

  it("shows nothing at all without a budget", async () => {
    const { el } = await render();
    expect(el.textContent!.trim()).toBe("");
    expect(el.querySelector("section, h3, hx-message")).toBeNull();
  });

  it("shows the error of a broken file in place of the section and reads it again", async () => {
    failure = "cannot load budgets: budgets.json: budget 1: unknown source `x`";
    const { fixture, el } = await render();
    expect(text(el.querySelector("hx-message")!)).toContain(failure);
    expect(el.querySelector("section")).toBeNull();
    failure = "";
    budgets = [use()];
    el.querySelector("button")!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(el.querySelectorAll("li")).toHaveLength(1);
    expect(el.querySelector("hx-message")).toBeNull();
  });

  it("reads the budgets again on refresh", async () => {
    const { fixture } = await render();
    TestBed.inject(FiltersService).bump();
    fixture.detectChanges();
    await fixture.whenStable();
    expect(calls).toBe(2);
  });
});
