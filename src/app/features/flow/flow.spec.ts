// @vitest-environment jsdom
import { NO_ERRORS_SCHEMA } from "@angular/core";
import { type ComponentFixture, TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { provideRouter } from "@angular/router";
import {
  HxCell,
  HxColumnHeader,
  HxDataTable,
  HxField,
  HxSelect,
  HxTree,
  HxTreeNodeTemplate,
  HxTab,
  HxTabContent,
  HxTabList,
  HxTabPanel,
  HxTabPanels,
  HxTabs,
} from "@gravionlabs/helix-ui";
import flowSample from "../../core/samples/flow.json";
import type { SessionGrowth } from "../../core/types";
import callTreeSample from "../../core/samples/call_tree.json";
import { FiltersService } from "../../core/filters.service";
import { StatusStub } from "../../ui/status.testing";
import { HelpLinkStub } from "../../ui/help-link.testing";
import { Ipc } from "../../core/ipc";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { tokenFormat } from "../../core/token-format.service";
import { CallTreeView } from "./call-tree";
import { errorRate, errorView, Flow, growthView } from "./flow";

describe("flow", () => {
  it("computes the error rate from calls, leaving unknown outcomes out of the errors", () => {
    const base = { source: "claude-code", tool: "Bash", unknown: 0, loops: 0 } as const;
    expect(errorRate({ ...base, calls: 4, errors: 1 })).toBe(0.25);
    expect(errorRate({ ...base, calls: 0, errors: 0 })).toBeNull();
  });
});

let payload: unknown = null;

const invoked: [string, Record<string, unknown> | undefined][] = [];
let listedSessions: unknown[] = [];

class FakeIpc extends Ipc {
  override async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    invoked.push([command, args]);
    let data = payload;
    if (command === "sessions") data = listedSessions;
    if (command === "call_tree") data = callTreeSample.data;
    return { schema_version: 2, data, warnings: 0, errors: [] } as T;
  }
}

async function render() {
  TestBed.overrideComponent(CallTreeView, {
    set: { imports: [StatusStub, HxField, HxSelect, HxTree, HxTreeNodeTemplate] },
  });
  TestBed.overrideComponent(Flow, {
    set: {
      imports: [
        HxDataTable,
        HxCell,
        HxColumnHeader,
        HxTabs,
        HxTabList,
        HxTab,
        HxTabPanels,
        HxTabPanel,
        HxTabContent,
        HelpLinkStub,
        CallTreeView,
      ],
      schemas: [NO_ERRORS_SCHEMA],
    },
  });
  const fixture = TestBed.createComponent(Flow);
  fixture.detectChanges();
  await fixture.whenStable();
  fixture.detectChanges();
  return { fixture, el: fixture.nativeElement as HTMLElement };
}

const column = (el: HTMLElement, index: number) =>
  [...el.querySelectorAll("hx-data-table tbody tr")].map((r) =>
    r.querySelectorAll("td")[index].textContent!.trim(),
  );

const tabs = (el: HTMLElement) => [...el.querySelectorAll<HTMLElement>('[role="tab"]')];

const headerButton = (el: HTMLElement, name: string) =>
  [...el.querySelectorAll<HTMLElement>("hx-data-table th button")].find((b) =>
    b.textContent!.includes(name),
  )!;

describe("growthView", () => {
  const row = {
    ...(flowSample.data.growth.sessions[0] as unknown as SessionGrowth),
    files_written: 2,
    files_read: 3,
  };

  it("has no value for what only a whole session has when it does not end in the period", () => {
    const view = growthView({ ...row, ended_in_period: false });
    expect(view).toMatchObject({
      requests: row.requests,
      first_tokens: null,
      last_tokens: null,
      peak_tokens: null,
      near_limit: null,
      files_written: null,
      files_read: null,
    });
  });

  it("keeps them for a session that ends in the period", () => {
    const view = growthView({ ...row, ended_in_period: true });
    expect(view).toMatchObject({ peak_tokens: row.peak_tokens, files_written: 2 });
  });
});

describe("Flow tables on helix", () => {
  const growth = (
    session: string,
    peak: number,
    compactions: number[],
    near: boolean,
    files: { written: number | null; read: number | null; measured: boolean } = {
      written: null,
      read: null,
      measured: false,
    },
  ) => ({
    source: "claude-code",
    session,
    project: "/home/me/work/demo",
    model: null,
    requests: 3,
    first_tokens: 10,
    last_tokens: 20,
    peak_tokens: peak,
    compactions,
    window: null,
    window_basis: null,
    near_limit: near,
    files_written: files.written,
    files_read: files.read,
    files_measured: files.measured,
    ended_in_period: true,
  });
  const tool = (name: string, calls: number, errors: number) => ({
    source: "opencode",
    tool: name,
    calls,
    errors,
    unknown: 0,
    loops: 0,
  });

  const edge = (
    from: string,
    to: string,
    values: Record<string, unknown>,
    usdMeasured: number,
    usdEstimated: number,
  ) => ({
    from,
    to,
    linked: true,
    runs: 1,
    sessions: 1,
    requests: 0,
    input: 0,
    cache_read: 0,
    cache_write: 0,
    output: 0,
    measured: true,
    usd_measured: usdMeasured,
    usd_estimated: usdEstimated,
    unpriced_requests: 0,
    ...values,
  });
  const openCalls = async () => {
    const rendered = await render();
    tabs(rendered.el)[3].click();
    rendered.fixture.detectChanges();
    return rendered;
  };

  beforeAll(() => {
    TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
  });
  beforeEach(() => {
    tokenFormat.set("full");
    invoked.length = 0;
    listedSessions = [
      { source: "claude-code", id: "newest", project: null, ended_at: null, requests: 1 },
      { source: "opencode", id: "older", project: null, ended_at: null, requests: 2 },
    ];
    payload = {
      growth: {
        sessions: [
          growth("aaaaaaaa-1", 100, [], false),
          growth("bbbbbbbb-2", 900, [50, 60], true, { written: 24, read: 3, measured: true }),
          growth("cccccccc-3", 500, [], false, { written: 2, read: 7, measured: false }),
        ],
      },
      errors: { tools: [tool("Bash", 4, 1), tool("Read", 0, 0), tool("Edit", 10, 5)], loops: [] },
      hooks: { hooks: [], permissions: [], unavailable: {} },
      calls: {
        nodes: [],
        edges: [
          edge("main", "Explore", { runs: 2, requests: 9, input: 1000, output: 500 }, 3, 0),
          edge("main", "review", { runs: 5, input: 20, measured: false }, 0, 1.5),
          edge("main", "lost", { linked: false, cache_read: 4, cache_write: 6 }, 0, 0),
          edge("Explore", "unpriced", { unpriced_requests: 2 }, 0, 0),
        ],
      },
    };
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
  });
  afterEach(() => TestBed.resetTestingModule());

  it("shows the growth rows sorted by peak with short ids, n/a-free text and flags", async () => {
    const { el } = await render();
    // Source, Session, Project, Model, Requests, First, Last, Peak, Compactions, Near limit
    expect(column(el, 1)).toEqual(["bbbbbbbb", "cccccccc", "aaaaaaaa"]);
    expect(column(el, 2)).toEqual(["work/demo", "work/demo", "work/demo"]);
    expect(column(el, 3)).toEqual(["-", "-", "-"]);
    expect(column(el, 7)).toEqual(["900", "500", "100"]);
    expect(column(el, 8)).toEqual(["2", "-", "-"]);
    expect(column(el, 9)).toEqual(["yes", "", ""]);
    expect(el.querySelector("th[aria-sort='descending']")!.textContent).toContain("Peak");
    const tips = [...el.querySelectorAll("hx-data-table tbody span[title]")].map((s) =>
      s.getAttribute("title"),
    );
    expect(tips).toContain("Size before each compaction: 50, 60");
  });

  it("sorts growth by a header click", async () => {
    const { fixture, el } = await render();
    headerButton(el, "Peak").click();
    fixture.detectChanges();
    expect(column(el, 1)).toEqual(["aaaaaaaa", "bbbbbbbb", "cccccccc"]);
  });

  it("shows the files of a session with a tilde for a count from tool calls and n/a without data", async () => {
    const { fixture, el } = await render();
    // ... Near limit (9), Files written (10), Files read (11)
    expect(column(el, 10)).toEqual(["24", "~2", "n/a"]);
    expect(column(el, 11)).toEqual(["~3", "~7", "n/a"]);
    headerButton(el, "Files written").click();
    fixture.detectChanges();
    headerButton(el, "Files written").click();
    fixture.detectChanges();
    // Largest first; the session without data stays last.
    expect(column(el, 1)).toEqual(["bbbbbbbb", "cccccccc", "aaaaaaaa"]);
    headerButton(el, "Files read").click();
    fixture.detectChanges();
    headerButton(el, "Files read").click();
    fixture.detectChanges();
    expect(column(el, 1)).toEqual(["cccccccc", "bbbbbbbb", "aaaaaaaa"]);
  });

  it("shows the error rate on the tools tab, n/a when there were no calls", async () => {
    const { fixture, el } = await render();
    tabs(el)[1].click();
    fixture.detectChanges();
    // Source, Tool, Calls, Errors, Error rate, Unknown, Retry loops
    expect(column(el, 1)).toEqual(["Edit", "Bash", "Read"]);
    expect(column(el, 4)).toEqual(["50.0%", "25.0%", "n/a"]);
  });

  it("switches the tables with the tabs and marks the active one", async () => {
    const { fixture, el } = await render();
    const headers = () =>
      [...el.querySelectorAll("hx-data-table thead th")].map((h) => h.textContent!).join("|");
    expect(tabs(el).map((t) => t.textContent!.trim())).toEqual([
      "Context growth",
      "Tool errors",
      "Hooks and permissions",
      "Calls",
      "Call tree",
    ]);
    expect(tabs(el).map((t) => t.getAttribute("aria-selected"))).toEqual([
      "true",
      "false",
      "false",
      "false",
      "false",
    ]);
    expect(headers()).toContain("Near limit");
    tabs(el)[2].click();
    fixture.detectChanges();
    expect(tabs(el)[2].getAttribute("aria-selected")).toBe("true");
    expect(headers()).toContain("Hook");
    expect(headers()).not.toContain("Near limit");
  });

  it("moves between the tabs with the arrow keys, Home and End", async () => {
    const { fixture, el } = await render();
    document.body.appendChild(el);
    const press = (key: string) => {
      const active = tabs(el).find((t) => t.tabIndex === 0)!;
      active.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
      fixture.detectChanges();
    };
    const selected = () => tabs(el).findIndex((t) => t.getAttribute("aria-selected") === "true");
    press("ArrowRight");
    expect(selected()).toBe(1);
    expect(document.activeElement).toBe(tabs(el)[1]);
    expect(column(el, 1)).toEqual(["Edit", "Bash", "Read"]);
    press("End");
    expect(selected()).toBe(4);
    press("Home");
    expect(selected()).toBe(0);
    press("ArrowLeft");
    expect(selected()).toBe(4);
    el.remove();
  });

  it("keeps the n/a error rate last in both sort directions", async () => {
    const { fixture, el } = await render();
    tabs(el)[1].click();
    fixture.detectChanges();
    headerButton(el, "Error rate").click();
    fixture.detectChanges();
    expect(column(el, 4)).toEqual(["25.0%", "50.0%", "n/a"]);
    headerButton(el, "Error rate").click();
    fixture.detectChanges();
    expect(el.querySelector("th[aria-sort='descending']")!.textContent).toContain("Error rate");
    expect(column(el, 4)).toEqual(["50.0%", "25.0%", "n/a"]);
  });

  it("has no column filter row, the filter bar filters by source", async () => {
    const { fixture, el } = await render();
    expect(el.querySelector("hx-data-table thead input")).toBeNull();
    tabs(el)[1].click();
    fixture.detectChanges();
    expect(el.querySelector("hx-data-table thead input")).toBeNull();
  });

  it("derives the sortable rate without counting unknown outcomes", () => {
    expect(errorView(tool("Bash", 4, 1)).rate).toBe(0.25);
    expect(errorView(tool("Bash", 0, 0)).rate).toBeNull();
  });

  it("says so when a table is empty", async () => {
    payload = { ...(payload as object), growth: { sessions: [] } };
    const { el } = await render();
    expect(el.querySelector("hx-data-table tbody")!.textContent).toContain(
      "No sessions with requests.",
    );
  });

  it("shows one row per relation in the order of the answer, with ~ and n/a", async () => {
    const { el } = await openCalls();
    // From, To, Runs, Sessions, Requests, Tokens, Cost
    expect(column(el, 1)).toEqual(["Explore", "review", "lost", "unpriced"]);
    expect(column(el, 2)).toEqual(["2", "5", "1", "1"]);
    expect(column(el, 3)).toEqual(["1", "1", "1", "1"]);
    expect(column(el, 4)).toEqual(["9", "0", "0", "0"]);
    expect(column(el, 5)).toEqual(["1,500", "~20", "10", "0"]);
    expect(column(el, 6)).toEqual(["$3.00", "~$1.50", "$0.00", "n/a"]);
  });

  it("marks a relation with an unknown caller with text and explains it", async () => {
    const { el } = await openCalls();
    expect(column(el, 0).map((c) => c.replace(/\s+/g, " "))).toEqual([
      "main",
      "main",
      "main (caller unknown)",
      "Explore",
    ]);
    expect(el.textContent).toContain("“Caller unknown” means");
  });

  it("sorts the calls by a header button and keeps n/a cost last", async () => {
    const { fixture, el } = await openCalls();
    headerButton(el, "Runs").click();
    fixture.detectChanges();
    expect(column(el, 2)).toEqual(["1", "1", "2", "5"]);
    headerButton(el, "Cost").click();
    fixture.detectChanges();
    expect(column(el, 6)).toEqual(["$0.00", "~$1.50", "$3.00", "n/a"]);
    headerButton(el, "Cost").click();
    fixture.detectChanges();
    expect(column(el, 6)).toEqual(["$3.00", "~$1.50", "$0.00", "n/a"]);
  });

  it("exports the relations from the calls tab as JSON and CSV", async () => {
    const { el } = await openCalls();
    // The stubbed header keeps its bindings as properties of the element.
    const header = el.querySelector("app-page-header") as unknown as Record<string, unknown>;
    expect(header["exportFormats"]).toEqual(["json", "csv"]);
    expect(header["exportOptions"]).toEqual({ section: "calls" });
  });

  const settle = async (fixture: ComponentFixture<Flow>) => {
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await fixture.whenStable();
    }
    fixture.detectChanges();
  };
  // The stubbed header keeps its bindings as properties of the element.
  const headerOf = (el: HTMLElement) =>
    el.querySelector("app-page-header") as unknown as Record<string, unknown>;
  const commands = () => invoked.map(([command]) => command);

  it("loads the tree only while its tab is open and keeps the filters across tabs", async () => {
    const { fixture, el } = await render();
    expect(commands()).toEqual(["flow"]);
    tabs(el)[4].click();
    await settle(fixture);
    expect(commands()).toEqual(["flow", "sessions", "call_tree"]);
    const [, args] = invoked[2];
    expect(args).toMatchObject({ source: "claude-code", id: "newest" });
    expect(args!["filters"]).toEqual(invoked[0][1]!["filters"]);
    expect(el.querySelector('[role="tree"]')).not.toBeNull();

    tabs(el)[0].click();
    await settle(fixture);
    expect(el.querySelector("app-call-tree")).toBeNull();
    TestBed.inject(FiltersService).sources.set(["claude-code"]);
    await settle(fixture);
    expect(commands().slice(3)).toEqual(["flow"]);
  });

  it("exports the tree of the shown session as JSON only", async () => {
    const { fixture, el } = await render();
    tabs(el)[4].click();
    await settle(fixture);
    expect(headerOf(el)["exportView"]).toBe("call-tree");
    expect(headerOf(el)["exportFormats"]).toEqual(["json"]);
    expect(headerOf(el)["exportOptions"]).toEqual({ source: "claude-code", session: "newest" });
    tabs(el)[0].click();
    await settle(fixture);
    expect(headerOf(el)["exportView"]).toBe("flow");
    expect(headerOf(el)["exportFormats"]).toEqual(["json", "csv"]);
  });

  it("offers no export of the tree without a session", async () => {
    listedSessions = [];
    const { fixture, el } = await render();
    tabs(el)[4].click();
    await settle(fixture);
    expect(headerOf(el)["exportView"]).toBeUndefined();
    expect(el.textContent).toContain("No sessions with requests for the selected filters.");
    expect(commands()).not.toContain("call_tree");
  });

  it("says that a period without runs has no agent runs", async () => {
    payload = { ...(payload as object), calls: { nodes: [], edges: [] } };
    const { el } = await openCalls();
    expect(el.querySelector("hx-data-table tbody")!.textContent).toContain(
      "No agent runs in the period.",
    );
  });

  it("links the glossary terms in the growth headers", async () => {
    const { el } = await render();
    const hrefs = [...el.querySelectorAll<HTMLAnchorElement>("hx-data-table th a.help")].map((a) =>
      a.getAttribute("href"),
    );
    expect(hrefs).toEqual([
      "/glossary?term=peak",
      "/glossary?term=compaction",
      "/glossary?term=near-limit",
    ]);
  });
});
