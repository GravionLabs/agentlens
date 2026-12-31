// @vitest-environment jsdom
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { TestBed } from "@angular/core/testing";
import { provideRouter, Router, type Routes, UrlSegment, UrlSegmentGroup } from "@angular/router";
import { HX_APP_INFO, provideHxAppInfo } from "@gravionlabs/helix-app";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { App, SHELL_SECTIONS, sectionOf } from "./app";
import { NAV, routes } from "./app.routes";
import { FiltersService } from "./core/filters.service";
import { LoadingService } from "./core/loading.service";
import { Ipc, SAMPLE_MODE } from "./core/ipc";
import { ZoomService } from "./core/zoom.service";

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
beforeEach(() => {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: false,
    media: query,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  TestBed.resetTestingModule();
  document.querySelectorAll(".cdk-overlay-container").forEach((e) => e.remove());
});

/** A route per view without a component, so the navigation runs without the views and their data. */
const viewRoutes: Routes = [
  { path: "", pathMatch: "full", redirectTo: "overview" },
  ...NAV.map((item) => ({ path: item.path, children: [] })),
  { path: "settings/:page", children: [] },
];

function render(
  invoke = vi.fn(async (command: string) =>
    // The role filter asks for the efficiency roles of the period.
    command === "efficiency" ? { data: { roles: [] } } : null,
  ),
  testRoutes: Routes = viewRoutes,
  sampleMode = false,
) {
  TestBed.configureTestingModule({
    providers: [
      provideRouter(testRoutes),
      { provide: Ipc, useValue: { invoke } },
      { provide: SAMPLE_MODE, useValue: sampleMode },
      // What provideTauriAppInfo() reads inside Tauri.
      provideHxAppInfo({ version: "0.1.0" }),
    ],
  });
  const fixture = TestBed.createComponent(App);
  fixture.detectChanges();
  return { fixture, el: fixture.nativeElement as HTMLElement, invoke };
}

describe("app", () => {
  it("has a router configuration", () => {
    expect(Array.isArray(routes)).toBe(true);
  });

  it("leaves every key to the page except the zoom shortcuts", () => {
    render();
    const press = (init: KeyboardEventInit) => {
      const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
      document.body.dispatchEvent(event);
      return event.defaultPrevented;
    };
    // A prevented keydown blocks typing and the submission of a form by Enter.
    expect(press({ key: "a" })).toBe(false);
    expect(press({ key: "Enter" })).toBe(false);
    expect(press({ key: "=", ctrlKey: true })).toBe(true);
    TestBed.inject(ZoomService).reset();
  });

  /** The entries of the activity bar, by position. */
  const entries = (el: HTMLElement, position: "top" | "bottom") =>
    [
      ...el.querySelectorAll<HTMLButtonElement>(
        position === "bottom"
          ? "hx-activity-bar .hx-activity-bar-bottom button"
          : "hx-activity-bar .hx-activity-bar-group:not(.hx-activity-bar-bottom) button",
      ),
    ].map((b) => b.getAttribute("aria-label"));
  const entry = (el: HTMLElement, label: string) =>
    el.querySelector<HTMLButtonElement>(`hx-activity-bar button[aria-label="${label}"]`)!;
  const sidebarLinks = (el: HTMLElement) => [
    ...el.querySelectorAll<HTMLAnchorElement>("nav[slot=sidebar] a[hx-list-row]"),
  ];
  const current = (el: HTMLElement) =>
    sidebarLinks(el)
      .filter((a) => a.getAttribute("aria-current") === "page")
      .map((a) => a.textContent?.trim());
  const pressed = (el: HTMLElement) =>
    [...el.querySelectorAll("hx-activity-bar button[aria-pressed=true]")].map((b) =>
      b.getAttribute("aria-label"),
    );
  async function open(url: string) {
    const rendered = render();
    await TestBed.inject(Router).navigateByUrl(url);
    rendered.fixture.detectChanges();
    return rendered;
  }

  it("frames the window with the app shell of helix-app", () => {
    const { el } = render();
    const shell = el.querySelector("hx-app-shell")!;
    expect(shell).not.toBeNull();
    expect(el.querySelector("helix-app-layout")).toBeNull();
    for (const part of [
      "hx-app-toolbar",
      "hx-activity-bar",
      "nav[slot=sidebar]",
      "hx-status-bar",
    ]) {
      expect(shell.querySelector(part), part).not.toBeNull();
    }
  });

  it("has one activity bar entry per section at the top, Glossary and Settings at the bottom", () => {
    const { el } = render();
    expect(entries(el, "top")).toEqual(["Data", "Optimize", "Analyze"]);
    expect(entries(el, "bottom")).toEqual(["Glossary", "Settings"]);
    const members = (g: string) => NAV.filter((n) => n.group === g).map((n) => n.label);
    expect(members("Data")).toEqual(["Sources", "Live", "Timeline", "Flow"]);
    expect(members("Optimize")).toEqual(["Skills", "Unused", "Context", "Advice"]);
    expect(members("Analyze")).toEqual(["Cost", "Efficiency", "Compare", "Resources"]);
    expect(NAV.filter((n) => !n.group).map((n) => n.label)).toEqual(["Glossary", "Settings"]);
  });

  it("lists the views of the selected section in the sidebar without leaving the open view", async () => {
    const { fixture, el } = await open("/overview");
    expect(sidebarLinks(el).map((a) => a.textContent?.trim())).toEqual([
      "Sources",
      "Live",
      "Timeline",
      "Flow",
    ]);
    entry(el, "Optimize").click();
    fixture.detectChanges();
    expect(sidebarLinks(el).map((a) => a.getAttribute("href"))).toEqual([
      "/skills",
      "/unused",
      "/context",
      "/advice",
    ]);
    expect(pressed(el)).toEqual(["Optimize"]);
    expect(TestBed.inject(Router).url).toBe("/overview");
  });

  it("navigates to a view on a click in the sidebar", async () => {
    const { fixture, el } = await open("/overview");
    entry(el, "Analyze").click();
    fixture.detectChanges();
    sidebarLinks(el)
      .find((a) => a.textContent?.trim() === "Efficiency")!
      .click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(TestBed.inject(Router).url).toBe("/efficiency");
    expect(current(el)).toEqual(["Efficiency"]);
  });

  it("opens the glossary directly from its entry", async () => {
    const { fixture, el } = await open("/cost");
    entry(el, "Glossary").click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(TestBed.inject(Router).url).toBe("/glossary");
    expect(pressed(el)).toEqual(["Glossary"]);
    expect(current(el)).toEqual(["Glossary"]);
  });

  const sidebarHidden = (el: HTMLElement) =>
    el.querySelector<HTMLElement>(".hx-app-shell-sidebar")?.hidden;

  it("opens the settings from its entry, without a sidebar list", async () => {
    const { fixture, el } = await open("/cost");
    for (let click = 0; click < 2; click++) {
      entry(el, "Settings").click();
      await fixture.whenStable();
      fixture.detectChanges();
      expect(TestBed.inject(Router).url).toBe("/settings");
      expect(pressed(el)).toEqual(["Settings"]);
      expect(sidebarHidden(el)).toBe(true);
    }
    // A section brings its list back.
    entry(el, "Data").click();
    fixture.detectChanges();
    expect(sidebarHidden(el)).toBe(false);
    expect(pressed(el)).toEqual(["Data"]);
  });

  it("selects Settings for every settings page and shows the sidebar again on leaving", async () => {
    const { fixture, el } = await open("/settings/appearance");
    expect(pressed(el)).toEqual(["Settings"]);
    expect(sidebarHidden(el)).toBe(true);
    entry(el, "Settings").click();
    await fixture.whenStable();
    expect(TestBed.inject(Router).url).toBe("/settings/appearance");
    await TestBed.inject(Router).navigateByUrl("/compare");
    fixture.detectChanges();
    expect(pressed(el)).toEqual(["Analyze"]);
    expect(sidebarHidden(el)).toBe(false);
  });

  it("collapses the sidebar when the selected section is chosen again", async () => {
    const { fixture, el } = await open("/overview");
    entry(el, "Data").click();
    fixture.detectChanges();
    expect(el.querySelector<HTMLElement>(".hx-app-shell-sidebar")?.hidden).toBe(true);
    entry(el, "Data").click();
    fixture.detectChanges();
    expect(el.querySelector<HTMLElement>(".hx-app-shell-sidebar")?.hidden).toBe(false);
  });

  it("selects the section of the open view on a deep link and on Back", async () => {
    const { fixture, el } = await open("/compare");
    expect(pressed(el)).toEqual(["Analyze"]);
    expect(current(el)).toEqual(["Compare"]);
    await TestBed.inject(Router).navigateByUrl("/unused");
    fixture.detectChanges();
    expect(pressed(el)).toEqual(["Optimize"]);
    expect(current(el)).toEqual(["Unused"]);
    // Back is a navigation to the previous URL: the section follows it, also after another was chosen.
    entry(el, "Data").click();
    await TestBed.inject(Router).navigateByUrl("/compare");
    fixture.detectChanges();
    expect(pressed(el)).toEqual(["Analyze"]);
    expect(current(el)).toEqual(["Compare"]);
  });

  it("reaches every route of the app from the navigation, at the same paths", () => {
    const views = routes.find((route) => route.path === "")?.children ?? [];
    // The settings have a route of their own, with a matcher instead of a path.
    const own = NAV.map((n) => n.path).filter((path) =>
      routes.some((route) =>
        route.matcher?.([new UrlSegment(path, {})], new UrlSegmentGroup([], {}), route),
      ),
    );
    const children = [...views.map((route) => route.path), ...own].filter(
      (path) => path && path !== "**",
    );
    expect(new Set(children)).toEqual(new Set(NAV.map((n) => n.path)));
    const reachable = SHELL_SECTIONS.flatMap((section) => section.items.map((item) => item.path));
    expect(reachable.sort()).toEqual(NAV.map((n) => n.path).sort());
    for (const item of NAV) expect(sectionOf(item.path)?.items).toContain(item);
  });

  it("refreshes the backend and then bumps the filters", async () => {
    const { fixture, el, invoke } = render();
    const filters = TestBed.inject(FiltersService);
    const before = filters.generation();
    const button = [...el.querySelectorAll<HTMLButtonElement>("hx-app-toolbar button")].find(
      (b) => b.textContent?.trim() === "Refresh",
    )!;
    button.click();
    await fixture.whenStable();
    expect(invoke).toHaveBeenCalledWith("refresh");
    expect(filters.generation()).toBe(before + 1);
  });

  it("shows Refreshing… instead of a clickable Refresh while an analysis loads", () => {
    const { fixture, el, invoke } = render();
    const labels = () =>
      [...el.querySelectorAll<HTMLButtonElement>("hx-app-toolbar button")].map((b) =>
        b.textContent?.trim(),
      );
    expect(labels()).toContain("Refresh");
    TestBed.inject(LoadingService).set(Symbol("t"), true);
    fixture.detectChanges();
    expect(labels()).toContain("Refreshing…");
    expect(labels()).not.toContain("Refresh");
    [...el.querySelectorAll<HTMLButtonElement>("hx-app-toolbar button")]
      .find((b) => b.textContent?.trim() === "Refreshing…")!
      .click();
    expect(invoke).not.toHaveBeenCalledWith("refresh");
  });

  it("zooms with Ctrl + and Ctrl 0 on the document", () => {
    localStorage.clear();
    render();
    const zoom = TestBed.inject(ZoomService);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "+", ctrlKey: true }));
    expect(zoom.factor()).toBe(1.1);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "-", ctrlKey: true }));
    expect(zoom.factor()).toBe(1);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "+", ctrlKey: true }));
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "0", ctrlKey: true }));
    expect(zoom.factor()).toBe(1);
  });

  it("shows the version and the controls in the status bar", async () => {
    const { fixture, el } = render();
    await fixture.whenStable();
    fixture.detectChanges();
    const bar = el.querySelector("hx-status-bar")!;
    expect(bar.querySelector("hx-status-version")?.textContent?.trim()).toBe("v0.1.0");
    expect(bar.querySelector("app-status-bar")?.getAttribute("slot")).toBe("end");
    expect(bar.querySelector('app-status-bar button[aria-label="Larger"]')).not.toBeNull();
    expect(
      bar.querySelector('app-status-bar button[aria-label$="round token counts"]'),
    ).not.toBeNull();
    expect(bar.querySelector("app-cli-tools")).not.toBeNull();
    expect(bar.querySelector("app-update-status")).not.toBeNull();
    expect(bar.querySelector(".sample")).toBeNull();
  });

  it("shows the sample note and badge, but no version, CLI tools or update state in the sample mode", async () => {
    const { fixture, el } = render(undefined, viewRoutes, true);
    await fixture.whenStable();
    fixture.detectChanges();
    const bar = el.querySelector("hx-status-bar")!;
    expect(bar.textContent).toContain("Nothing here is read from your machine.");
    expect(bar.querySelector(".sample")).not.toBeNull();
    expect(bar.querySelector("a.demo-link")).not.toBeNull();
    expect(bar.querySelector("hx-status-version")).toBeNull();
    expect(bar.querySelector("app-cli-tools")).toBeNull();
    expect(bar.querySelector("app-update-status")).toBeNull();
  });

  it("shows no version when the app info has none (outside Tauri)", async () => {
    TestBed.overrideProvider(HX_APP_INFO, { useValue: { version: "", channel: "stable" } });
    const { fixture, el } = render();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(el.querySelector("hx-status-bar hx-status-version")).toBeNull();
  });

  it("renders the filter bar and Refresh once, in the toolbar", () => {
    const { el } = render();
    expect(el.querySelectorAll("app-filter-bar")).toHaveLength(1);
    expect(
      el.querySelector("hx-app-toolbar .hx-app-toolbar-start > app-filter-bar"),
    ).not.toBeNull();
    const end = el.querySelector("hx-app-toolbar .hx-app-toolbar-end")!;
    expect([...end.children].map((c) => c.tagName)).toEqual(["BUTTON"]);
  });

  it("keeps the filter bar with its text while an analysis loads and the window is resized", async () => {
    const { fixture, el } = await open("/overview");
    const bar = el.querySelector("app-filter-bar");
    TestBed.inject(LoadingService).set(Symbol("t"), true);
    window.dispatchEvent(new Event("resize"));
    await TestBed.inject(Router).navigateByUrl("/cost");
    fixture.detectChanges();
    expect(el.querySelector("app-filter-bar")).toBe(bar);
  });

  it("shows the progress bar only while loading", () => {
    const { fixture, el } = render();
    expect(el.querySelector('[role="progressbar"]')).toBeNull();
    TestBed.inject(LoadingService).set(Symbol("t"), true);
    fixture.detectChanges();
    expect(el.querySelector('[role="progressbar"]')).not.toBeNull();
  });
});
