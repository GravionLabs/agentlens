// @vitest-environment jsdom
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { HxSettingItem, HxSettingsRegistry, hxFilterSettings } from "@gravionlabs/helix-app";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { appConfig } from "../app.config";
import { tokens } from "./format";
import { Ipc } from "./ipc";
import { LiveService } from "./live.service";
import { FIXED_TIME_ZONE, TimeZoneService } from "./time-zone.service";
import { TokenFormatService } from "./token-format.service";
import { ZoomService } from "./zoom.service";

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
  configure();
});
const ZONES = ["Europe/Zurich", "Mars/Olympus", "America/Lima"];

function configure(zones: string[] = ZONES, pinned: string | null = null): void {
  const ipc = { invoke: () => Promise.resolve(zones) };
  TestBed.configureTestingModule({
    providers: [
      ...appConfig.providers,
      { provide: Ipc, useValue: ipc },
      { provide: FIXED_TIME_ZONE, useValue: pinned },
    ],
  });
}

afterEach(() => {
  TestBed.inject(TimeZoneService).set("");
  TestBed.inject(TokenFormatService).set("full");
  TestBed.resetTestingModule();
  vi.unstubAllGlobals();
  localStorage.clear();
  document.documentElement.classList.remove("app-dark");
});

const registry = () => TestBed.inject(HxSettingsRegistry);

/** An item of a page, read again as the view does. */
function item<K extends HxSettingItem["kind"]>(page: string, id: string, kind: K) {
  const found = registry()
    .resolve(page)!
    .sections()
    .flatMap((section) => section.items)
    .find((candidate) => candidate.id === id);
  expect(found?.kind).toBe(kind);
  return found as Extract<HxSettingItem, { kind: K }>;
}

/** The ids of the items that a search finds. */
function search(query: string): string[] {
  return hxFilterSettings(registry().groups(), query)
    .flatMap((group) => group.pages)
    .flatMap((page) => page.sections())
    .flatMap((section) => section.items.map((found) => found.id));
}

describe("app settings", () => {
  it("lists AgentLens between the shared groups", () => {
    expect(
      registry()
        .groups()
        .map((group) => group.title),
    ).toEqual(["Appearance & Behavior", "AgentLens", "General"]);
  });

  it("adds the interface size to the Appearance page, in percent", () => {
    const zoom = TestBed.inject(ZoomService);
    const size = item("appearance", "size", "number");
    const reset = item("appearance", "size-reset", "action");
    expect([size.min, size.max, size.step]).toEqual([70, 160, 10]);
    expect(size.get()).toBe(100);
    expect(reset.disabled!()).toBe(true);

    void size.set(130);
    expect(zoom.factor()).toBe(1.3);
    expect(reset.disabled!()).toBe(false);
    zoom.zoomIn();
    expect(size.get()).toBe(140);

    void reset.run();
    expect(zoom.factor()).toBe(1);
    expect(reset.disabled!()).toBe(true);
  });

  it("switches the token format on the Display page", () => {
    const format = TestBed.inject(TokenFormatService);
    const counts = item("display", "token-counts", "segmented");
    expect(counts.options.map((option) => option.label)).toEqual([
      "Full (2,114,305)",
      "Rounded (2.11 M)",
    ]);
    expect(counts.get()).toBe("full");

    void counts.set("rounded");
    expect(format.mode()).toBe("rounded");
    expect(tokens(2114305)).toContain("M");
    format.set("full");
    expect(counts.get()).toBe("full");
  });

  const timeZone = () => item("display", "time-zone", "select");
  const zoneOptions = () => timeZone().options.map((option) => option.value);
  /** Lets the backend's list of zones arrive. */
  const answered = () => {
    // Reading the registry runs the start-up of the app, which asks the backend for its zones.
    registry();
    return new Promise((resolve) => setTimeout(resolve));
  };

  it("offers the system's zone and those that backend and webview know", async () => {
    await answered();
    expect(timeZone().label).toBe("Time zone");
    expect(timeZone().options[0].label).toBe("System (default)");
    expect(zoneOptions()).toEqual(["", "Europe/Zurich", "America/Lima"]);
    expect(timeZone().get()).toBe("");
    expect(timeZone().disabled!()).toBe(false);
  });

  it("saves the time zone and keeps it for a new injector", async () => {
    void timeZone().set("America/Lima");
    expect(TestBed.inject(TimeZoneService).zone()).toBe("America/Lima");

    TestBed.resetTestingModule();
    configure();
    await answered();
    expect(timeZone().get()).toBe("America/Lima");
  });

  it.each(["Mars/Olympus", "Asia/Tokyo"])(
    "takes the system's zone for %s, unknown to webview or backend",
    async (stored) => {
      localStorage.setItem("agentlens.timezone", stored);
      TestBed.resetTestingModule();
      configure();
      await answered();
      expect(timeZone().get()).toBe("");
      expect(TestBed.inject(TimeZoneService).zone()).toBeNull();
    },
  );

  it("keeps a pinned zone whatever is stored", async () => {
    localStorage.setItem("agentlens.timezone", "America/Lima");
    TestBed.resetTestingModule();
    configure(["UTC"], "UTC");
    await answered();
    expect(timeZone().get()).toBe("UTC");
    expect(timeZone().disabled!()).toBe(true);
    expect(timeZone().disabledReason!()).toContain("demo");
  });

  it("keeps both values for a new injector", () => {
    void item("appearance", "size", "number").set(120);
    void item("display", "token-counts", "segmented").set("rounded");

    TestBed.resetTestingModule();
    configure();

    expect(item("appearance", "size", "number").get()).toBe(120);
    expect(item("display", "token-counts", "segmented").get()).toBe("rounded");
  });

  it("offers the minutes of the Live view and keeps the choice", () => {
    const minutes = item("display", "live-minutes", "segmented");
    expect(minutes.label).toBe("Live view: minutes");
    expect(minutes.options.map((option) => option.value)).toEqual(["5", "15", "30", "60"]);
    expect(minutes.get()).toBe("15");

    void minutes.set("60");
    expect(TestBed.inject(LiveService).minutes()).toBe(60);

    TestBed.resetTestingModule();
    configure();
    expect(item("display", "live-minutes", "segmented").get()).toBe("60");
  });

  it("finds the items by search", () => {
    expect(search("rounded")).toEqual(["token-counts"]);
    expect(search("zoom")).toEqual(["size", "size-reset"]);
  });
});
