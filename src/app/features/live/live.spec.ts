// @vitest-environment jsdom
import { NO_ERRORS_SCHEMA } from "@angular/core";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { HxCell, HxDataTable } from "@gravionlabs/helix-ui";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { FiltersService } from "../../core/filters.service";
import { Ipc } from "../../core/ipc";
import { LiveService } from "../../core/live.service";
import { LoadingService } from "../../core/loading.service";
import { tokenFormat } from "../../core/token-format.service";
import { FIXED_TIME_ZONE, TimeZoneService } from "../../core/time-zone.service";
import type { LiveSession } from "../../core/types";
import { StatusStub } from "../../ui/status.testing";
import { Live, liveRow } from "./live";

const session = (over: Partial<LiveSession>): LiveSession => ({
  source: "claude-code",
  id: "a",
  project: "/work/team/demo",
  worktree: null,
  branch: "main",
  model: "claude-test-1",
  started_at: "2026-10-01T11:00:00Z",
  last_event_at: "2026-10-01T11:59:00Z",
  requests: 4,
  input: 1,
  output: 1,
  cache_read: 1,
  cache_write: 1,
  measured_usd: 0,
  estimated_usd: 1.5,
  unpriced_requests: 0,
  ai_credits: 0,
  context_tokens: 84_210,
  context_window: 200_000,
  context_share: 0.42105,
  running_subagents: { count: 1, measured: false },
  ...over,
});

let sessions: LiveSession[] = [];
let failure: string | null = null;
let calls: Record<string, unknown>[] = [];

class FakeIpc extends Ipc {
  override async invoke<T>(_: string, args?: Record<string, unknown>): Promise<T> {
    calls.push(args!);
    if (failure) throw new Error(failure);
    return {
      schema_version: 2,
      data: { at: "2026-10-01T12:00:00Z", since: "2026-10-01T11:45:00Z", sessions },
      warnings: 0,
      errors: [],
    } as T;
  }
}

async function render() {
  TestBed.overrideComponent(Live, {
    set: { imports: [HxDataTable, HxCell, StatusStub], schemas: [NO_ERRORS_SCHEMA] },
  });
  // Pins the zone of the times to UTC.
  TestBed.inject(TimeZoneService);
  const fixture = TestBed.createComponent(Live);
  const settle = async (ms = 0) => {
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(ms);
    fixture.detectChanges();
  };
  await settle();
  const el = fixture.nativeElement as HTMLElement;
  const column = (index: number) =>
    [...el.querySelectorAll("tbody tr")].map((r) =>
      r.querySelectorAll("td")[index]?.textContent!.trim(),
    );
  return { fixture, el, settle, column };
}

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  tokenFormat.set("full");
  sessions = [session({})];
  failure = null;
  calls = [];
  TestBed.configureTestingModule({
    providers: [
      { provide: Ipc, useClass: FakeIpc },
      { provide: FIXED_TIME_ZONE, useValue: "UTC" },
    ],
  });
});
afterEach(() => {
  TestBed.resetTestingModule();
  vi.useRealTimers();
});

describe("liveRow", () => {
  it("adds measured and estimated cost and marks what the client did not report", () => {
    expect(liveRow(session({ measured_usd: 1 }))).toMatchObject({
      cost: 2.5,
      costText: "~$2.50",
      costEstimated: true,
    });
    expect(liveRow(session({ measured_usd: 2, estimated_usd: 0 }))).toMatchObject({
      costText: "$2.00",
      costEstimated: false,
    });
    expect(
      liveRow(session({ measured_usd: 2, estimated_usd: 0, unpriced_requests: 1 })),
    ).toMatchObject({ costText: "~$2.00" });
  });

  it("has n/a, not zero, for what is unknown", () => {
    const row = liveRow(
      session({
        unpriced_requests: 4,
        estimated_usd: 0,
        context_tokens: null,
        context_share: null,
        running_subagents: null,
      }),
    );
    expect(row).toMatchObject({
      cost: null,
      costText: "n/a",
      context: null,
      share: null,
      subagents: null,
      subagentsText: "n/a",
      subagentsEstimated: false,
    });
  });

  it("marks a count of subagents that was not measured", () => {
    expect(liveRow(session({})).subagentsText).toBe("~1");
    expect(liveRow(session({ running_subagents: { count: 2, measured: true } }))).toMatchObject({
      subagentsText: "2",
      subagentsEstimated: false,
    });
  });
});

describe("Live view", () => {
  it("lists the figures of each session and the time of the update", async () => {
    const { el } = await render();
    const cells = [...el.querySelectorAll("tbody tr td")].map((td) => td.textContent!.trim());
    expect(cells).toEqual([
      "Claude Code",
      "team/demo",
      "main",
      "claude-test-1",
      "4",
      "~$1.50",
      "84,210",
      "42%",
      "~1",
      "11:59:00",
    ]);
    expect(el.textContent).toContain("Updated 12:00:00.");
    expect(el.textContent).toContain("the period does not");
    expect(calls[0]).toMatchObject({ minutes: 15 });
  });

  it("updates every 15 seconds without the progress bar and keeps the sorting", async () => {
    sessions = [
      session({ id: "a", requests: 1 }),
      session({ id: "b", requests: 9, last_event_at: "2026-10-01T11:58:00Z" }),
    ];
    const { el, settle, column } = await render();
    expect(column(4)).toEqual(["1", "9"]);
    const header = [...el.querySelectorAll<HTMLElement>("thead th")][4];
    (header.querySelector("button") ?? header).click();
    await settle();
    (header.querySelector("button") ?? header).click();
    await settle();
    expect(column(4)).toEqual(["9", "1"]);

    sessions = [session({ id: "a", requests: 20 }), session({ id: "b", requests: 9 })];
    await settle(15_000);
    expect(calls).toHaveLength(2);
    expect(column(4)).toEqual(["20", "9"]);
    expect(TestBed.inject(LoadingService).busy()).toBe(false);
  });

  it("names the minutes without an active session and applies a new setting at once", async () => {
    sessions = [];
    const { el, settle } = await render();
    expect(el.textContent).toContain("No session was active in the last 15 minutes.");
    TestBed.inject(LiveService).set(60);
    await settle();
    expect(calls.at(-1)).toMatchObject({ minutes: 60 });
    expect(el.textContent).toContain("No session was active in the last 60 minutes.");
  });

  it("keeps the last list after a failed update, shows the error and goes on", async () => {
    const { el, settle, column } = await render();
    failure = "disk gone";
    await settle(15_000);
    expect(el.querySelector("app-status")!.textContent).toContain("disk gone");
    expect(column(0)).toEqual(["Claude Code"]);
    failure = null;
    await settle(15_000);
    expect(calls).toHaveLength(3);
    expect(el.querySelector("app-status")!.textContent).not.toContain("disk gone");
  });

  it("updates at once on Refresh and on a filter change, not on a period change", async () => {
    const { settle } = await render();
    const filters = TestBed.inject(FiltersService);
    filters.setSince("7d");
    await settle();
    expect(calls).toHaveLength(1);
    filters.bump();
    await settle();
    expect(calls).toHaveLength(2);
    filters.setProject("/work/demo");
    await settle();
    expect(calls.at(-1)).toMatchObject({ filters: { project: "/work/demo" } });
  });

  it("stops updating when it is closed", async () => {
    const { fixture } = await render();
    fixture.destroy();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toHaveLength(1);
    expect(vi.getTimerCount()).toBe(0);
  });
});
