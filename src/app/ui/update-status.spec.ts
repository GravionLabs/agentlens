// @vitest-environment jsdom
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { TestBed } from "@angular/core/testing";
import {
  HX_UPDATE_BACKEND,
  type HxUpdateBackend,
  type HxUpdateInfo,
  HxUpdateService,
} from "@gravionlabs/helix-app";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { UpdateStatus } from "./update-status";

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
afterEach(() => TestBed.resetTestingModule());

const newer: HxUpdateInfo = { version: "0.5.0", notes: "", date: null };

/** A backend whose steps the test sets; by default it finds `newer` and installs and restarts without error. */
function backend(overrides: Partial<HxUpdateBackend> = {}) {
  return {
    check: vi.fn<HxUpdateBackend["check"]>(async () => newer),
    install: vi.fn<HxUpdateBackend["install"]>(async () => undefined),
    relaunch: vi.fn<HxUpdateBackend["relaunch"]>(async () => undefined),
    ...overrides,
  };
}

function render(fake: HxUpdateBackend = backend()) {
  TestBed.configureTestingModule({ providers: [{ provide: HX_UPDATE_BACKEND, useValue: fake }] });
  const fixture = TestBed.createComponent(UpdateStatus);
  fixture.detectChanges();
  const service = TestBed.inject(HxUpdateService);
  const el = fixture.nativeElement as HTMLElement;
  const text = () => el.textContent ?? "";
  const buttons = () =>
    Array.from(el.querySelectorAll("button")).map((b) => (b.textContent ?? "").trim());
  const click = async (label: string) => {
    Array.from(el.querySelectorAll("button"))
      .find((b) => (b.textContent ?? "").trim() === label)!
      .click();
    await fixture.whenStable();
    fixture.detectChanges();
  };
  return { fixture, service, el, text, buttons, click };
}

describe("UpdateStatus", () => {
  it("does not check before the user clicks", async () => {
    const fake = backend();
    const { fixture, buttons } = render(fake);
    await fixture.whenStable();
    expect(fake.check).not.toHaveBeenCalled();
    expect(buttons()).toEqual(["Check for updates"]);
  });

  it("shows a failed check with its error and retries it on click", async () => {
    const fake = backend({
      check: vi.fn(async () => {
        throw "Could not check for updates: offline";
      }),
    });
    const { text, buttons, click } = render(fake);
    await click("Check for updates");
    expect(text()).toContain("Update check failed");
    expect(text()).toContain("offline");
    expect(buttons()).toEqual(["Check for updates"]);
    await click("Check for updates");
    expect(fake.check).toHaveBeenCalledTimes(2);
  });

  it("shows a failed installation with its error and offers only the retry", async () => {
    const fake = backend({
      install: vi.fn(async () => {
        throw new Error("Could not install the update: no package");
      }),
    });
    const { text, buttons, click } = render(fake);
    await click("Check for updates");
    await click("Install and restart");
    expect(text()).toContain("Update failed");
    expect(text()).not.toContain("Update check failed");
    expect(text()).toContain("no package");
    expect(buttons()).toEqual(["Install and restart"]);
    await click("Install and restart");
    expect(fake.install).toHaveBeenCalledTimes(2);
    expect(fake.check).toHaveBeenCalledTimes(1);
  });

  it("restarts after a successful installation", async () => {
    const fake = backend();
    const { click } = render(fake);
    await click("Check for updates");
    await click("Install and restart");
    expect(fake.install).toHaveBeenCalledTimes(1);
    expect(fake.relaunch).toHaveBeenCalledTimes(1);
  });

  it("shows a failed restart with its error and offers a new check", async () => {
    const fake = backend({
      relaunch: vi.fn(async () => {
        throw "restart the application by hand";
      }),
    });
    const { text, buttons, click } = render(fake);
    await click("Check for updates");
    await click("Install and restart");
    expect(text()).toContain("Restart failed");
    expect(text()).toContain("restart the application by hand");
    expect(buttons()).toEqual(["Check for updates"]);
  });

  it("shows the progress of the download while installing", async () => {
    let progress: (percent: number | null) => void = () => undefined;
    let finish: () => void = () => undefined;
    const fake = backend({
      install: vi.fn(
        (onProgress) =>
          new Promise<void>((resolve) => {
            progress = onProgress;
            finish = resolve;
          }),
      ),
    });
    const { fixture, text, buttons, click } = render(fake);
    await click("Check for updates");
    await click("Install and restart");
    expect(text()).toContain("Installing the update…");
    expect(text()).not.toContain("%");
    expect(buttons()).toEqual([]);
    progress(42);
    fixture.detectChanges();
    expect(text()).toContain("42%");
    finish();
    await fixture.whenStable();
  });
});

describe("UpdateStatus buttons", () => {
  const classes = (el: HTMLElement) =>
    Array.from(el.querySelectorAll("button")).map((b) => ({
      text: (b.textContent ?? "").trim(),
      hx: b.classList.contains("hx-button"),
      link: b.classList.contains("hx-button-link"),
      outlined: b.classList.contains("hx-button-outlined"),
      disabled: b.disabled,
    }));

  it("renders the check as a link hx-button and the installation as an outlined one", async () => {
    const { el, click } = render();
    expect(classes(el)).toEqual([
      { text: "Check for updates", hx: true, link: true, outlined: false, disabled: false },
    ]);
    await click("Check for updates");
    expect(classes(el)).toEqual([
      { text: "Install and restart", hx: true, link: false, outlined: true, disabled: false },
    ]);
  });

  it("disables the check button while a check runs", async () => {
    let finish: (value: HxUpdateInfo | null) => void = () => undefined;
    const fake = backend({ check: vi.fn(() => new Promise((resolve) => (finish = resolve))) });
    const { fixture, el, service } = render(fake);
    const check = service.check();
    fixture.detectChanges();
    expect(classes(el)[0]).toMatchObject({ text: "Check for updates", disabled: true });
    finish(null);
    await check;
    fixture.detectChanges();
    expect(classes(el)[0]).toMatchObject({ disabled: false });
  });
});

describe("UpdateStatus messages", () => {
  it("renders a failed check as an alert with its text", async () => {
    const { el, click } = render(
      backend({
        check: vi.fn(async () => {
          throw "Could not check for updates: offline";
        }),
      }),
    );
    await click("Check for updates");
    const alert = el.querySelector('[role="alert"]')!;
    expect(alert.textContent).toContain("Update check failed");
    expect(alert.textContent).toContain("offline");
  });

  it("renders an up to date result as a status, not an alert", async () => {
    const { el, text, click } = render(backend({ check: vi.fn(async () => null) }));
    await click("Check for updates");
    expect(text()).toContain("Up to date");
    expect(el.querySelector('[role="status"]')?.textContent).toContain("Up to date");
    expect(el.querySelector('[role="alert"]')).toBeNull();
  });

  it("renders an available update as a status with the version", async () => {
    const { el, click } = render();
    await click("Check for updates");
    expect(el.querySelector('[role="status"]')?.textContent).toContain(
      "Version 0.5.0 is available",
    );
    expect(el.querySelector('[role="alert"]')).toBeNull();
  });
});
