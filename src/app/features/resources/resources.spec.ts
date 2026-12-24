// @vitest-environment jsdom
import { NO_ERRORS_SCHEMA } from "@angular/core";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { provideRouter } from "@angular/router";
import {
  HxCell,
  HxColumnHeader,
  HxDataTable,
  HxMessage,
  HxSelectButton,
} from "@gravionlabs/helix-ui";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { FiltersService } from "../../core/filters.service";
import { cpuTime, memory } from "../../core/format";
import { Ipc } from "../../core/ipc";
import sample from "../../core/samples/resources.json";
import { HelpLinkStub } from "../../ui/help-link.testing";
import { keyLabel, Resources } from "./resources";

const empty = {
  rows: [
    {
      key: "s1",
      sessions: 1,
      sessions_with_data: 0,
      peak_memory: null,
      cpu_time: null,
      samples: null,
    },
  ],
  commands: [],
  sessions: 1,
  sessions_with_data: 0,
  sessions_without_data: 1,
  notes: [],
};

let reports: Record<string, unknown> = {};
let asked: unknown[] = [];

class FakeIpc extends Ipc {
  override async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (command === "resources") asked.push(args?.["by"]);
    const data = reports[args?.["by"] as string] ?? sample.data;
    return { schema_version: 2, data, warnings: 0, errors: [] } as T;
  }
}

async function settle(fixture: { detectChanges(): void; whenStable(): Promise<unknown> }) {
  fixture.detectChanges();
  await fixture.whenStable();
  fixture.detectChanges();
}

async function render() {
  TestBed.overrideComponent(Resources, {
    set: {
      imports: [HxDataTable, HxCell, HxColumnHeader, HxMessage, HxSelectButton, HelpLinkStub],
      schemas: [NO_ERRORS_SCHEMA],
    },
  });
  const fixture = TestBed.createComponent(Resources);
  await settle(fixture);
  return { fixture, el: fixture.nativeElement as HTMLElement };
}

const cells = (el: HTMLElement, table = 0) =>
  [...el.querySelectorAll("hx-data-table")[table].querySelectorAll("tbody tr")].map((r) =>
    [...r.querySelectorAll("td")].map((td) => td.textContent!.trim()),
  );

const choose = async (fixture: Parameters<typeof settle>[0], el: HTMLElement, label: string) => {
  [...el.querySelectorAll<HTMLButtonElement>("hx-select-button button")]
    .find((b) => b.textContent!.trim() === label)!
    .click();
  await settle(fixture);
};

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
beforeEach(() => {
  localStorage.clear();
  reports = {};
  asked = [];
  TestBed.configureTestingModule({
    providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
  });
});
afterEach(() => TestBed.resetTestingModule());

describe("Resources", () => {
  it("renders the groups and the commands of the sample", async () => {
    const { el } = await render();
    const [row] = sample.data.rows;
    expect(cells(el)).toHaveLength(sample.data.rows.length);
    expect(cells(el)[0]).toEqual([
      keyLabel("session", row.key),
      String(row.sessions),
      String(row.sessions_with_data),
      "600.0 MiB",
      "PSS",
      `~${cpuTime(row.cpu_time!.millis)}`,
      String(row.samples!.count),
    ]);
    expect(cells(el, 1).map((c) => c[0])).toEqual(sample.data.commands.map((c) => c.command));
    expect(cells(el, 1)[0][2]).toBe("300.0 MiB");
  });

  it("filters the commands by the command column", async () => {
    const { fixture, el } = await render();
    const input = el.querySelectorAll("hx-data-table")[1].querySelector<HTMLInputElement>("input")!;
    const wanted = sample.data.commands[0].command;
    input.value = wanted;
    input.dispatchEvent(new Event("input"));
    await settle(fixture);
    expect(cells(el, 1).map((c) => c[0])).toEqual(
      sample.data.commands.map((c) => c.command).filter((c) => c.includes(wanted)),
    );
    input.value = "no such command";
    input.dispatchEvent(new Event("input"));
    await settle(fixture);
    expect(cells(el, 1)).toEqual([["No commands were sampled."]]);
  });

  it("loads the report of the chosen grouping", async () => {
    reports["issue"] = {
      ...sample.data,
      rows: [{ ...sample.data.rows[0], key: "#12" }],
    };
    const { fixture, el } = await render();
    await choose(fixture, el, "Issue");
    expect(asked).toEqual(["session", "issue"]);
    expect(cells(el).map((c) => c[0])).toEqual(["#12"]);
    expect(el.querySelector("hx-data-table thead")!.textContent).toContain("Issue");
  });

  it("runs again when the filter bar changes", async () => {
    const { fixture } = await render();
    TestBed.inject(FiltersService).setSince("7d");
    await settle(fixture);
    expect(asked).toEqual(["session", "session"]);
  });

  it("says that no data was found for a report without samples, and recovers", async () => {
    reports["session"] = empty;
    const { fixture, el } = await render();
    expect(el.textContent).toContain("No resource data found");
    expect(el.textContent).toContain("sessions run in poimen");
    expect(el.querySelector("hx-data-table")).toBeNull();
    await choose(fixture, el, "Project");
    expect(el.textContent).not.toContain("No resource data found");
    expect(el.querySelectorAll("hx-data-table")).toHaveLength(2);
  });

  it("shows n/a for a group without samples and sorts it last in both directions", async () => {
    const [big] = sample.data.rows;
    const small = {
      ...big,
      key: "small",
      peak_memory: { ...big.peak_memory!, bytes: 1024 ** 2 },
      cpu_time: { millis: 1, measured: false },
    };
    reports["session"] = {
      ...sample.data,
      rows: [...empty.rows, small, big],
      sessions_without_data: 1,
    };
    const { fixture, el } = await render();
    const keys = () => cells(el).map((c) => c[0]);
    expect(keys()).toEqual([big.key, "small", "s1"]);
    expect(cells(el)[2].slice(3)).toEqual(["n/a", "n/a", "n/a", "n/a"]);
    // Another column starts ascending.
    [...el.querySelectorAll<HTMLElement>("th button")]
      .find((b) => b.textContent!.includes("CPU time"))!
      .click();
    await settle(fixture);
    expect(keys()).toEqual(["small", big.key, "s1"]);
    expect(el.textContent).toContain("1 sessions without resource data");
  });

  it("formats memory and CPU time with a tilde for estimates", () => {
    expect(memory(512)).toBe("512 B");
    expect(memory(1024 ** 2)).toBe("1.0 MiB");
    expect(memory(1.5 * 1024 ** 3, true)).toBe("~1.5 GiB");
    expect(memory(1024 ** 3 - 1)).toBe("1.0 GiB");
    expect(cpuTime(1500, true)).toBe("~1.5s");
    expect(cpuTime(59_990)).toBe("1m00s");
    expect(cpuTime(185_000)).toBe("3m05s");
    expect(cpuTime(3_720_000)).toBe("1h02m");
    expect(keyLabel("project", "/work/team/demo")).toBe("team/demo");
    expect(keyLabel("branch", "feat/12-demo")).toBe("feat/12-demo");
  });
});
