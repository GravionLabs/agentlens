// @vitest-environment jsdom
import { Component } from "@angular/core";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { Router, RouterOutlet } from "@angular/router";
import {
  HX_SETTINGS_GROUP_APPEARANCE,
  HX_SETTINGS_GROUP_GENERAL,
  HxSettingsRegistry,
} from "@gravionlabs/helix-app";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { appConfig } from "../../app.config";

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
  localStorage.clear();
});
afterEach(() => {
  TestBed.resetTestingModule();
  vi.unstubAllGlobals();
  localStorage.clear();
  document.documentElement.classList.remove("app-dark");
});

@Component({ imports: [RouterOutlet], template: "<router-outlet />" })
class Host {}

/** The settings route with the providers and routes of the app. */
async function open(url: string) {
  TestBed.configureTestingModule({ providers: appConfig.providers });
  const fixture = TestBed.createComponent(Host);
  const settle = async () => {
    await fixture.whenStable();
    fixture.detectChanges();
    await fixture.whenStable();
  };
  await TestBed.inject(Router).navigateByUrl(url);
  await settle();
  const el = fixture.nativeElement as HTMLElement;
  const crumb = () => el.querySelector("h1")?.textContent?.replace(/\s+/g, " ").trim();
  const node = (label: string) =>
    [...el.querySelectorAll<HTMLElement>("[role=treeitem]")].find((item) =>
      item.textContent?.includes(label),
    )!;
  return { fixture, el, settle, crumb, node };
}

describe("settings", () => {
  it.each(["/settings", "/settings/appearance", "/settings/unknown"])(
    "shows the Appearance page at %s",
    async (url) => {
      const { el, crumb } = await open(url);
      expect(el.querySelector("hx-settings-view")).not.toBeNull();
      expect(crumb()).toBe("Appearance & Behavior › Appearance");
    },
  );

  it("registers Appearance & Behavior first and General last, and lists no empty group", async () => {
    const { el } = await open("/settings");
    const ids = TestBed.inject(HxSettingsRegistry)
      .groups()
      .map((group) => group.id);
    expect(ids).toEqual([HX_SETTINGS_GROUP_APPEARANCE, "agentlens", HX_SETTINGS_GROUP_GENERAL]);
    const tree = el.querySelector("hx-tree")!;
    expect(tree.textContent).toContain("Appearance & Behavior");
    expect(tree.textContent).toContain("AgentLens");
    expect(tree.textContent).not.toContain("General");
  });

  it("navigates to the page the view selects and shows the page of the route", async () => {
    const { el, settle, crumb } = await open("/settings");
    // A second page, as a later setting adds one.
    TestBed.inject(HxSettingsRegistry).registerPage({
      id: "probe",
      group: HX_SETTINGS_GROUP_GENERAL,
      title: "Probe",
      sections: () => [],
    });
    await settle();
    const view = el.querySelector("hx-settings-view");
    [...el.querySelectorAll<HTMLElement>(".hx-tree-node-label")]
      .find((label) => label.textContent?.trim() === "Probe")!
      .click();
    await settle();
    expect(TestBed.inject(Router).url).toBe("/settings/probe");
    expect(crumb()).toBe("General › Probe");
    // The first navigation from `/settings` keeps the view, and with it the search and the focus.
    expect(el.querySelector("hx-settings-view")).toBe(view);

    await TestBed.inject(Router).navigateByUrl("/settings/appearance");
    await settle();
    expect(crumb()).toBe("Appearance & Behavior › Appearance");
    expect(el.querySelector("hx-settings-view")).toBe(view);
  });

  it("switches the color mode at once and keeps it", async () => {
    const { el, settle } = await open("/settings/appearance");
    const choose = async (label: string) => {
      [...el.querySelectorAll<HTMLButtonElement>("hx-select-button button")]
        .find((button) => button.textContent?.trim() === label)!
        .click();
      await settle();
    };
    const stored = () => JSON.parse(localStorage.getItem("agentlens.theme") ?? "null");
    await choose("Dark");
    expect(document.documentElement.classList.contains("app-dark")).toBe(true);
    expect(stored()).toMatchObject({ mode: "dark" });
    await choose("Light");
    expect(document.documentElement.classList.contains("app-dark")).toBe(false);
    expect(stored()).toMatchObject({ mode: "light" });
  });

  it("remembers a closed group when the view is created again", async () => {
    const first = await open("/settings");
    first
      .node("Appearance & Behavior")
      .dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    await first.settle();
    expect(JSON.parse(localStorage.getItem("agentlens.settings.collapsed")!)).toEqual([
      HX_SETTINGS_GROUP_APPEARANCE,
    ]);
    TestBed.resetTestingModule();

    const again = await open("/settings");
    expect(again.node("Appearance & Behavior").getAttribute("aria-expanded")).toBe("false");
  });

  it("opens with every group when the stored value is unusable", async () => {
    localStorage.setItem("agentlens.settings.collapsed", "{broken");
    const { node } = await open("/settings");
    expect(node("Appearance & Behavior").getAttribute("aria-expanded")).toBe("true");
  });
});
