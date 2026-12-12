// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { ApplicationInitStatus } from "@angular/core";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import {
  HX_APP_INFO,
  HX_UPDATE_BACKEND,
  HxUpdateService,
  noopUpdateBackend,
} from "@gravionlabs/helix-app";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./app";
import { appConfig } from "./app.config";
import { Ipc } from "./core/ipc";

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
  TestBed.resetTestingModule();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** Pretends to run inside Tauri; returns the mock that answers every command. */
function insideTauri(version = "1.2.3", identifier = "dev.gravionlabs.agentlens") {
  const answers: Record<string, unknown> = {
    "plugin:app|version": version,
    "plugin:app|identifier": identifier,
    "plugin:helix|update_check": null,
  };
  const invoke = vi.fn(async (command: string) => answers[command] ?? null);
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke, transformCallback: () => 0 });
  return invoke;
}

/** The analyses answer empty; only the update path goes through the Tauri mock. */
const analyses = {
  invoke: async (command: string) =>
    command === "efficiency" ? { data: { roles: [] }, warnings: 0, errors: [] } : null,
};

async function setup(): Promise<void> {
  TestBed.configureTestingModule({
    providers: [...appConfig.providers, { provide: Ipc, useValue: analyses }],
  });
  await TestBed.inject(ApplicationInitStatus).donePromise;
}

const checks = (invoke: ReturnType<typeof insideTauri>) =>
  invoke.mock.calls.filter(([command]) => command === "plugin:helix|update_check").length;

describe("the providers of the app", () => {
  it("updates through tauri-plugin-helix inside Tauri", async () => {
    const invoke = insideTauri();
    await setup();
    const backend = TestBed.inject(HX_UPDATE_BACKEND);
    expect(backend).not.toBe(noopUpdateBackend);
    await backend.check();
    expect(checks(invoke)).toBe(1);
  });

  it("reads the version of the running app", async () => {
    insideTauri("1.2.3");
    await setup();
    expect(TestBed.inject(HX_APP_INFO)).toEqual({ version: "1.2.3", channel: "stable" });
    expect(TestBed.inject(HxUpdateService).version).toBe("1.2.3");
  });

  it("never finds an update and has no version outside Tauri", async () => {
    await setup();
    expect(TestBed.inject(HX_UPDATE_BACKEND)).toBe(noopUpdateBackend);
    expect(TestBed.inject(HX_APP_INFO).version).toBe("");
  });

  it("makes no update check without the user: nothing calls start()", async () => {
    const invoke = insideTauri();
    const start = vi.spyOn(HxUpdateService.prototype, "start");
    await setup();
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(start).not.toHaveBeenCalled();
    expect(checks(invoke)).toBe(0);
    expect(TestBed.inject(HxUpdateService).state()).toEqual({ status: "idle" });
    fixture.destroy();
  });
});

describe("the Tauri side of the updater", () => {
  const read = (path: string) => readFileSync(path, "utf8");

  it("has one version for the helix packages and the crate", () => {
    const manifest = JSON.parse(read("package.json")) as Record<string, Record<string, string>>;
    const packages = Object.keys({ ...manifest["dependencies"], ...manifest["devDependencies"] });
    const versions = packages
      .filter((name) => name.startsWith("@gravionlabs/helix-"))
      .map(
        (name) =>
          (JSON.parse(read(`node_modules/${name}/package.json`)) as { version: string }).version,
      );
    const tag = /^tauri-plugin-helix = .*tag = "v([^"]+)"/m.exec(read("src-tauri/Cargo.toml"))?.[1];
    expect(packages).toContain("@gravionlabs/helix-app");
    expect(packages).toContain("@gravionlabs/helix-tauri");
    expect(tag).toBeDefined();
    expect(new Set([...versions, tag])).toEqual(new Set([tag]));
  });

  it("grants only the update commands of the plugin, not its storage commands", () => {
    const capability = JSON.parse(read("src-tauri/capabilities/default.json")) as {
      permissions: string[];
    };
    const helix = capability.permissions.filter((p) => p.startsWith("helix:"));
    expect(helix.sort()).toEqual(["helix:allow-update-check", "helix:allow-update-install"]);
  });

  it("registers tauri-plugin-helix and not tauri-plugin-updater a second time", () => {
    const lib = read("src-tauri/src/lib.rs");
    expect(lib).toContain(".plugin(tauri_plugin_helix::init())");
    expect(lib).not.toContain("tauri_plugin_updater");
    expect(read("src-tauri/Cargo.toml")).not.toMatch(/^tauri-plugin-updater\b/m);
  });
});
