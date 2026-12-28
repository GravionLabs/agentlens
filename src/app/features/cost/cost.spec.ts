// @vitest-environment jsdom
import { NO_ERRORS_SCHEMA } from "@angular/core";
import {
  HxButton,
  HxCell,
  HxChip,
  HxDataTable,
  HxField,
  HxInput,
  HxSelect,
} from "@gravionlabs/helix-ui";
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { provideRouter } from "@angular/router";
import { beforeAll, beforeEach, afterEach, describe, expect, it } from "vitest";
import { Ipc } from "../../core/ipc";
import { tokenFormat } from "../../core/token-format.service";
import type { CostRow, SessionCost } from "../../core/types";
import type { CostData, WithoutReport } from "../../core/types";
import { WithoutService } from "../../core/without.service";
import type { BarRow } from "../../ui/stacked-bars";
import {
  Cost,
  money,
  outcomeText,
  outcomeView,
  perResultText,
  sessionView,
  signedUsd,
  whatIfView,
  withoutViews,
} from "./cost";

const row = (over: Partial<CostRow>): CostRow => ({
  key: "m",
  requests: 2,
  input: 0,
  output: 0,
  cache_read: 0,
  cache_write: 0,
  measured_usd: 0,
  estimated_usd: 0,
  unpriced_requests: 0,
  premium_requests: 0,
  ai_credits: 0,
  ...over,
});

describe("cost money", () => {
  it("marks computed values with a tilde and mixes both like the CLI", () => {
    expect(money(row({ estimated_usd: 1.5 }))).toBe("~$1.50");
    expect(money(row({ measured_usd: 2 }))).toBe("$2.00");
    expect(money(row({ measured_usd: 2, estimated_usd: 1.5 }))).toBe("$2.00 + ~$1.50");
  });

  it("says unpriced instead of showing zero when nothing has a price", () => {
    expect(money(row({ unpriced_requests: 2 }))).toBe("unpriced");
    expect(money(row({ requests: 0 }))).toBe("$0.00");
  });
});

const session = (over: Partial<SessionCost>): SessionCost => ({
  source: "claude-code",
  session: "s1",
  project: null,
  started_at: null,
  duration_ms: null,
  issue: null,
  issue_source: null,
  models: [],
  requests: 2,
  main_requests: 2,
  peak_context: 0,
  input: 10,
  cache_read: 0,
  cache_write: 0,
  output: 5,
  measured_usd: 0,
  estimated_usd: 1,
  unpriced_requests: 0,
  subagent_usd: 0,
  commits: 2,
  pull_requests: 1,
  outcome_measured: false,
  ended_in_period: true,
  ...over,
});

describe("cost per session", () => {
  it("marks counts read from tool calls with a tilde and shows n/a for unsupported sources", () => {
    expect(outcomeText(2, true)).toBe("2");
    expect(outcomeText(2, false)).toBe("~2");
    expect(outcomeText(0, false)).toBe("~0");
    expect(outcomeText(null, false)).toBe("n/a");
  });

  it("keeps the raw counts for sorting next to their text", () => {
    const v = sessionView(session({ commits: 3, pull_requests: null, outcome_measured: true }));
    expect([v.commits, v.commitsText]).toEqual([3, "3"]);
    expect([v.pullRequests, v.pullRequestsText]).toEqual([null, "n/a"]);
  });
});

describe("cost per result", () => {
  it("shows the cost per commit and per pull request of a measured row without a tilde", () => {
    const v = outcomeView(
      row({
        measured_usd: 6,
        commits: 3,
        pull_requests: 1,
        outcome_measured: true,
        usd_per_commit: 2,
        usd_per_pull_request: 6,
      }),
    );
    expect([v.commitsText, v.pullRequestsText]).toEqual(["3", "1"]);
    expect([v.perCommitText, v.perPullRequestText]).toEqual(["$2.00", "$6.00"]);
    expect([v.perCommit, v.perPullRequest]).toEqual([2, 6]);
    expect(v.outcomeEstimated).toBe(false);
  });

  it("marks the cost per result with a tilde for tool-call counts or estimated cost", () => {
    const fromTools = outcomeView(
      row({ measured_usd: 3, commits: 1, outcome_measured: false, usd_per_commit: 3 }),
    );
    expect([fromTools.commitsText, fromTools.perCommitText]).toEqual(["~1", "~$3.00"]);
    const estimated = outcomeView(
      row({
        measured_usd: 3,
        commits: 1,
        outcome_measured: true,
        usd_per_commit: 3,
        outcome_cost_estimated: true,
      }),
    );
    expect([estimated.commitsText, estimated.perCommitText]).toEqual(["1", "~$3.00"]);
  });

  it("writes n/a, never zero, for a row without a count, a commit or a price", () => {
    const noData = outcomeView(row({ measured_usd: 1 }));
    expect([noData.commitsText, noData.perCommitText, noData.perCommit]).toEqual([
      "n/a",
      "n/a",
      null,
    ]);
    const noCommit = outcomeView(
      row({ measured_usd: 1, commits: 0, pull_requests: 0, outcome_measured: true }),
    );
    expect([noCommit.commitsText, noCommit.perCommitText, noCommit.perPullRequestText]).toEqual([
      "0",
      "n/a",
      "n/a",
    ]);
    expect(perResultText(undefined, true)).toBe("n/a");
  });

  it("gives a session the two cost columns", () => {
    const v = sessionView(
      session({
        commits: 2,
        outcome_measured: true,
        usd_per_commit: 2,
        outcome_cost_estimated: true,
      }),
    );
    expect([v.perCommitText, v.perPullRequestText]).toEqual(["~$2.00", "n/a"]);
  });

  it("has no results for a session that does not end in the period, only its cost", () => {
    const v = sessionView(
      session({
        estimated_usd: 1,
        usd_per_commit: 2,
        usd_per_pull_request: 4,
        ended_in_period: false,
      }),
    );
    expect(v.costText).toBe("~$1.00");
    expect([v.commits, v.pullRequests, v.perCommit, v.perPullRequest]).toEqual([
      null,
      null,
      null,
      null,
    ]);
    expect([v.commitsText, v.pullRequestsText, v.perCommitText, v.perPullRequestText]).toEqual([
      "n/a",
      "n/a",
      "n/a",
      "n/a",
    ]);
  });

  it("marks the cost of a session priced as another version", () => {
    const priced_as = { "claude-opus-5-9": "claude-opus-5", "gpt-5-9": "gpt-5" };
    const v = sessionView(session({ estimated_usd: 1, priced_as }));
    expect(v.costText).toBe("~$1.00 (priced as claude-opus-5, gpt-5)");
  });
});

describe("cost what-if", () => {
  it("computes the difference and signs it", () => {
    const v = whatIfView({
      model: "m",
      requests: 1,
      actual_usd: 3,
      what_if_usd: 1,
      excluded_requests: 0,
    });
    expect(v.diff).toBe(-2);
    expect(signedUsd(v.diff)).toBe("-$2.00");
    expect(signedUsd(1.5)).toBe("+$1.50");
    expect(signedUsd(-2, true)).toBe("-~$2.00");
  });

  it("has no prices and no difference for a row whose requests are all excluded", () => {
    const v = whatIfView({
      model: "m",
      requests: 0,
      actual_usd: 0,
      what_if_usd: 0,
      excluded_requests: 2,
    });
    expect([v.actual_usd, v.what_if_usd, v.diff]).toEqual([null, null, null]);
    expect(signedUsd(v.diff, true)).toBe("n/a");
    expect(v.excluded_requests).toBe(2);
  });
});

let rows: CostRow[] = [];
let sessions: SessionCost[] | undefined;
const baseRows = [
  row({ key: "model-a", requests: 1, input: 99999, output: 9999, measured_usd: 0.5 }),
  row({ key: "model-b", requests: 7, input: 10, output: 5, estimated_usd: 2 }),
  row({ key: "model-c", requests: 3, input: 20, output: 7, unpriced_requests: 3 }),
];

let withoutReport: WithoutReport | null = null;
let whatIfReport: CostData["what_if"] = null;
let pricedAsModels: CostData["report"]["priced_as_models"];
/** Keeps every request open, for the loading state. */
let pending = false;
let lastArgs: Record<string, unknown> = {};
let failure = "";

class FakeIpc extends Ipc {
  override async invoke<T>(_command: string, args?: Record<string, unknown>): Promise<T> {
    lastArgs = args ?? {};
    if (lastArgs["whatIf"] === "nope") throw "no price for the what-if model `nope`";
    if (failure) throw failure;
    if (pending) await new Promise(() => undefined);
    const data = {
      report: {
        rows,
        total: rows[0],
        unpriced_models: {},
        priced_as_models: pricedAsModels,
        sessions,
      },
      what_if: whatIfReport,
      without: withoutReport,
    };
    return { schema_version: 2, data, warnings: 0, errors: [] } as T;
  }
}

describe("Cost table on helix", () => {
  beforeAll(() => {
    TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
  });
  beforeEach(() => {
    localStorage.clear();
    tokenFormat.set("rounded");
    rows = baseRows;
    sessions = undefined;
    withoutReport = null;
    whatIfReport = null;
    pricedAsModels = undefined;
    pending = false;
    lastArgs = {};
    failure = "";
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
  });
  afterEach(() => {
    TestBed.resetTestingModule();
    document.querySelectorAll(".cdk-overlay-container").forEach((e) => e.remove());
  });

  async function render(before: (w: WithoutService) => void = () => undefined) {
    // Signal inputs of app components need the Angular compiler plugin; only helix is rendered.
    TestBed.overrideComponent(Cost, {
      set: {
        imports: [HxDataTable, HxCell, HxField, HxSelect, HxInput, HxButton, HxChip],
        schemas: [NO_ERRORS_SCHEMA],
      },
    });
    before(TestBed.inject(WithoutService));
    const fixture = TestBed.createComponent(Cost);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  }

  const firstColumn = (el: HTMLElement) =>
    [...el.querySelectorAll("hx-data-table tbody tr")].map((r) =>
      r.querySelector("td")!.textContent!.trim(),
    );

  it("renders the rows sorted by cost, descending, with n/a-free text and a tilde", async () => {
    const { el } = await render();
    expect(firstColumn(el)).toEqual(["model-b", "model-a", "model-c"]);
    const text = el.querySelector("hx-data-table tbody")!.textContent!;
    expect(text).toContain("~$2.00");
    expect(text).toContain("unpriced");
    expect(el.querySelector("th[aria-sort='descending']")!.textContent).toContain("Cost");
  });

  const headerButton = (el: HTMLElement, name: string) =>
    [...el.querySelectorAll<HTMLElement>("hx-data-table th button")].find((b) =>
      b.textContent!.includes(name),
    )!;

  const family = { "claude-opus-5-9": "claude-opus-5" };

  it("says which models were priced as another version and marks their rows with text", async () => {
    rows = [
      row({ key: "claude-opus-5-9", estimated_usd: 2, priced_as: family }),
      row({ key: "claude-opus-5", estimated_usd: 1 }),
    ];
    pricedAsModels = {
      "claude-opus-5-9": { priced_as: "claude-opus-5", requests: 12 },
      "claude-opus-5-8": { priced_as: "claude-opus-5", requests: 1 },
    };
    whatIfReport = {
      target: "claude-haiku-4-5",
      rows: [
        {
          model: "claude-opus-5-9",
          requests: 12,
          actual_usd: 2,
          what_if_usd: 1,
          excluded_requests: 0,
        },
      ],
      total: {
        model: "total",
        requests: 12,
        actual_usd: 2,
        what_if_usd: 1,
        excluded_requests: 0,
      },
    };
    const { el } = await render();
    const tables = el.querySelectorAll("hx-data-table");
    const cells = [...tables[0].querySelectorAll("tbody tr")].map((r) => r.textContent!);
    expect(cells[0]).toContain("~$2.00 (priced as claude-opus-5)");
    expect(cells[1]).not.toContain("priced as");
    expect(el.querySelector(".total")!.textContent).toContain("(priced as claude-opus-5)");
    expect(tables[1].textContent).toContain("claude-opus-5-9 (priced as claude-opus-5)");
    expect(tables[1].textContent).toContain("Total (priced as claude-opus-5)");
    expect(el.textContent!.replace(/\s+/g, " ")).toContain(
      "Priced as another version: claude-opus-5-9 as claude-opus-5 (12 requests), claude-opus-5-8 as claude-opus-5 (1 request).",
    );
  });

  it("shows neither the line nor a mark when no model was priced as another version", async () => {
    const { el } = await render();
    expect(el.textContent).not.toContain("riced as another");
    expect(el.textContent).not.toContain("(priced as");
  });

  it("sorts by a header click: ascending first, then descending", async () => {
    const { fixture, el } = await render();
    headerButton(el, "Requests").click();
    fixture.detectChanges();
    expect(firstColumn(el)).toEqual(["model-a", "model-c", "model-b"]);
    expect(el.querySelector("th[aria-sort='ascending']")!.textContent).toContain("Requests");
    headerButton(el, "Requests").click();
    fixture.detectChanges();
    expect(firstColumn(el)).toEqual(["model-b", "model-c", "model-a"]);
    expect(el.querySelector("th[aria-sort='descending']")!.textContent).toContain("Requests");
  });

  it("shows the premium requests column only when a row has premium requests", async () => {
    const without = await render();
    expect(without.el.querySelector("hx-data-table thead")!.textContent).not.toContain("Premium");
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
    rows = [...baseRows, row({ key: "model-d", premium_requests: 4 })];
    const withPremium = await render();
    expect(withPremium.el.querySelector("hx-data-table thead")!.textContent).toContain(
      "Premium requests",
    );
  });

  it("shows the AI credits column and the total only when a row has credits, apart from the cost", async () => {
    const without = await render();
    expect(without.el.querySelector("hx-data-table thead")!.textContent).not.toContain(
      "AI credits",
    );
    expect(without.el.querySelector(".total")!.textContent).not.toContain("AI credits");
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
    rows = [row({ key: "model-d", requests: 3, ai_credits: 0.256 }), ...baseRows];
    const withCredits = await render();
    const text = withCredits.el.querySelector("hx-data-table")!.textContent!;
    expect(withCredits.el.querySelector("hx-data-table thead")!.textContent).toContain(
      "AI credits",
    );
    expect(text).toContain("0.26");
    expect(withCredits.el.querySelector(".total")!.textContent).toContain("0.26 AI credits");
  });

  it("pages above 50 rows and shows everything on one page below", async () => {
    const small = await render();
    expect(firstColumn(small.el)).toHaveLength(3);
    expect(small.el.querySelector("hx-paginator")).toBeNull();
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
    rows = Array.from({ length: 51 }, (_, i) => row({ key: `m-${i}`, measured_usd: i + 1 }));
    const large = await render();
    expect(firstColumn(large.el)).toHaveLength(50);
    expect(large.el.querySelector("hx-paginator")).not.toBeNull();
  });

  it("puts the exact token count in the tooltip while counts are rounded", async () => {
    const { el } = await render();
    const titles = [...el.querySelectorAll("hx-data-table tbody span[title]")].map((s) =>
      s.getAttribute("title"),
    );
    expect(titles).toContain("99,999");
    expect(titles).toContain("model-a");
  });

  const report: WithoutReport = {
    rows: [
      {
        item: "demo",
        kind: "skill",
        installations: 2,
        requests: 4,
        tokens: { count: 1200, measured: false },
        cost_usd: 0.5,
        unpriced_requests: 0,
        detail: "",
      },
      {
        item: "github",
        kind: "mcp-server",
        installations: 1,
        requests: 3,
        tokens: { count: 300, measured: false },
        cost_usd: 0,
        unpriced_requests: 3,
        detail: "",
      },
    ],
    total: {
      requests: 7,
      tokens: { count: 1500, measured: false },
      cost_usd: 0.5,
      unpriced_requests: 3,
    },
    notes: ["Estimated: from listing sizes."],
    warnings: ["`skill:gone` matched nothing installed"],
  };

  it("shows no chips and no without table while the list is empty", async () => {
    const { el } = await render();
    expect(el.querySelector(".chips")).toBeNull();
    expect(el.textContent).not.toContain("What if removed");
    expect(lastArgs["without"]).toEqual([]);
  });

  it("shows one removable chip per item and asks the analysis with the list", async () => {
    const { fixture, el } = await render((w) => {
      w.add("skill", "demo");
      w.add("mcp-server", "github");
    });
    const chips = [...el.querySelectorAll(".chip")].map((c) =>
      c.textContent!.replace(/\s+/g, " ").trim(),
    );
    expect(chips).toEqual(["skill:demo", "mcp-server:github"]);
    expect(lastArgs["without"]).toEqual(["skill:demo", "mcp-server:github"]);
    el.querySelector<HTMLButtonElement>('.chip button[aria-label="Remove skill:demo"]')!.click();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(TestBed.inject(WithoutService).items()).toEqual(["mcp-server:github"]);
    expect(lastArgs["without"]).toEqual(["mcp-server:github"]);
  });

  type View = Awaited<ReturnType<typeof render>>;

  const settle = async ({ fixture }: View) => {
    // An error of the analysis resets the what-if, which starts a second request.
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await fixture.whenStable();
    }
    fixture.detectChanges();
  };

  const input = (el: HTMLElement) => el.querySelector<HTMLInputElement>("form input[hx-input]")!;
  const button = (el: HTMLElement, name: string) =>
    [...el.querySelectorAll<HTMLButtonElement>("form button[hx-button]")].find(
      (b) => b.textContent!.trim() === name,
    )!;

  async function type(view: View, text: string) {
    input(view.el).value = text;
    input(view.el).dispatchEvent(new Event("input", { bubbles: true }));
    await settle(view);
  }

  /** The text of the elements `aria-describedby` of the input names. */
  const description = (el: HTMLElement) =>
    (input(el).getAttribute("aria-describedby") ?? "")
      .split(" ")
      .map((id) => el.querySelector(`[id="${id}"]`)?.textContent?.trim() ?? "")
      .join(" ");

  it("labels both fields, describes the input and has one filled primary button", async () => {
    const view = await render();
    await settle(view);
    const { el } = view;
    const labels = [...el.querySelectorAll("form hx-field label")];
    expect(labels.map((l) => l.textContent!.trim())).toEqual([
      "Group by",
      "What if everything ran on…",
    ]);
    expect(labels[1].getAttribute("for")).toBe(input(el).id);
    expect(description(el)).toContain("model id prefix");
    expect(input(el).getAttribute("aria-invalid")).toBeNull();
    const primary = [...el.querySelectorAll("form button[hx-button]")].filter(
      (b) => !b.classList.contains("hx-button-text"),
    );
    expect(primary.map((b) => b.textContent!.trim())).toEqual(["Compare"]);
    expect(button(el, "Compare").type).toBe("submit");
    expect(button(el, "Clear").type).toBe("button");
    expect(button(el, "Clear").disabled).toBe(true);
  });

  it("regroups by the choice of the select", async () => {
    const view = await render();
    view.el.querySelector<HTMLElement>('hx-select [role="combobox"]')!.click();
    await settle(view);
    [...document.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((o) => o.textContent!.trim() === "Branch")!
      .click();
    await settle(view);
    expect(lastArgs["by"]).toBe("branch");
  });

  it("shows the commits and pull requests of each session when grouped by session", async () => {
    sessions = [
      session({
        session: "s-measured",
        estimated_usd: 3,
        outcome_measured: true,
        usd_per_commit: 1.5,
        usd_per_pull_request: 3,
        outcome_cost_estimated: true,
      }),
      session({
        session: "s-estimated",
        estimated_usd: 2,
        commits: 1,
        pull_requests: 0,
        usd_per_commit: 2,
      }),
      session({
        session: "s-unsupported",
        source: "otel",
        estimated_usd: 1,
        commits: null,
        pull_requests: null,
      }),
    ];
    const view = await render();
    view.el.querySelector<HTMLElement>('hx-select [role="combobox"]')!.click();
    await settle(view);
    [...document.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((o) => o.textContent!.trim() === "Session")!
      .click();
    await settle(view);
    expect(lastArgs["by"]).toBe("session");
    const header = view.el.querySelector("hx-data-table thead")!.textContent!;
    expect(header).toContain("Commits");
    expect(header).toContain("Pull requests");
    const cells = [...view.el.querySelectorAll("hx-data-table tbody tr")].map((r) =>
      [...r.querySelectorAll("td")].map((c) => c.textContent!.trim()).slice(-4),
    );
    expect(cells).toEqual([
      ["2", "1", "~$1.50", "~$3.00"],
      ["~1", "~0", "~$2.00", "n/a"],
      ["n/a", "n/a", "n/a", "n/a"],
    ]);
  });

  async function groupBy(view: Awaited<ReturnType<typeof render>>, label: string) {
    view.el.querySelector<HTMLElement>('hx-select [role="combobox"]')!.click();
    await settle(view);
    [...document.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((o) => o.textContent!.trim() === label)!
      .click();
    await settle(view);
  }

  it("shows the outcome columns and the note for a mixed row when grouped by project", async () => {
    rows = [
      row({
        key: "/work/demo",
        measured_usd: 6,
        commits: 3,
        pull_requests: 1,
        outcome_measured: true,
        outcome_partial: true,
        usd_per_commit: 2,
        usd_per_pull_request: 6,
      }),
    ];
    const view = await render();
    await groupBy(view, "Project");
    const header = view.el.querySelector("hx-data-table thead")!.textContent!;
    expect(header).toContain("Per commit");
    expect(header).toContain("Per pull request");
    const cells = [...view.el.querySelectorAll("hx-data-table tbody tr td")].map((c) =>
      c.textContent!.trim(),
    );
    expect(cells.slice(-4)).toEqual(["3", "1", "$2.00", "$6.00"]);
    expect(view.el.textContent).toContain("leave out sessions of sources without commit data");
  });

  it("marks a session that did not end in the period and explains its missing results", async () => {
    sessions = [
      session({ session: "s-ended" }),
      session({ session: "s-open", ended_in_period: false }),
    ];
    const view = await render();
    view.el.querySelector<HTMLElement>('hx-select [role="combobox"]')!.click();
    await settle(view);
    [...document.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((o) => o.textContent!.trim() === "Session")!
      .click();
    await settle(view);
    const rows = [...view.el.querySelectorAll("hx-data-table tbody tr")].map((r) => r.textContent!);
    const marked = rows.filter((r) => r.includes("did not end in the period"));
    expect(marked).toHaveLength(1);
    expect(marked[0]).toContain("s-open");
    expect(view.el.textContent).toContain("belong to the period in which it ends");
  });

  const dayRows = [
    row({
      key: "2026-10-01",
      requests: 2,
      input: 11,
      cache_read: 22,
      cache_write: 33,
      output: 44,
      measured_usd: 0.25,
      estimated_usd: 0.5,
    }),
    row({ key: "2026-10-02", requests: 0 }),
    row({ key: "2026-10-03", requests: 1, estimated_usd: 2, ai_credits: 1.5, premium_requests: 3 }),
    row({ key: "(no date)", requests: 1, unpriced_requests: 1 }),
  ];

  it("asks for the days and draws one bar per day, in the order of the report", async () => {
    rows = dayRows;
    const view = await render();
    expect(view.el.querySelector("app-stacked-bars")).toBeNull();
    await groupBy(view, "Day");
    expect(lastArgs["by"]).toBe("day");
    // The export menu of the header gets the grouping, so JSON and CSV carry the day rows.
    const header = view.el.querySelector("app-page-header") as unknown as {
      exportOptions: { by: string };
    };
    expect(header.exportOptions.by).toBe("day");
    expect(view.el.querySelector("app-stacked-bars")).not.toBeNull();
    const bars = (view.fixture.componentInstance as unknown as { dayBars(): BarRow[] }).dayBars();
    expect(
      bars.map((b) => [b.label, b.total, b.segments.map((s) => [s.value, s.estimated])]),
    ).toEqual([
      [
        "2026-10-01",
        "$0.25 + ~$0.50",
        [
          [0.25, false],
          [0.5, true],
        ],
      ],
      [
        "2026-10-02",
        "$0.00",
        [
          [0, false],
          [0, true],
        ],
      ],
      [
        "2026-10-03",
        "~$2.00",
        [
          [0, false],
          [2, true],
        ],
      ],
      [
        "(no date)",
        "unpriced",
        [
          [0, false],
          [0, true],
        ],
      ],
    ]);
  });

  it("lists the day rows below the bars with the tokens per class and no outcomes", async () => {
    rows = dayRows;
    const view = await render();
    await groupBy(view, "Day");
    const bars = view.el.querySelector("app-stacked-bars")!;
    const table = view.el.querySelector("hx-data-table")!;
    expect(bars.compareDocumentPosition(table) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const header = [...table.querySelectorAll("thead th")].map((c) => c.textContent!.trim());
    expect(header).toEqual([
      "Day",
      "Requests",
      "Input",
      "Cache read",
      "Cache write",
      "Output",
      "Cost",
      "Premium requests",
      "AI credits",
    ]);
    expect(firstColumn(view.el)).toEqual(["2026-10-01", "2026-10-02", "2026-10-03", "(no date)"]);
    const first = [...table.querySelectorAll("tbody tr td")].slice(0, 7);
    expect(first.map((c) => c.textContent!.trim())).toEqual([
      "2026-10-01",
      "2",
      "11",
      "22",
      "33",
      "44",
      "$0.25 + ~$0.50",
    ]);
    expect(view.el.querySelector(".total")!.textContent).not.toContain("commits");
  });

  it("goes back to the order by cost and drops the bars after the grouping by day", async () => {
    const view = await render();
    await groupBy(view, "Day");
    await groupBy(view, "Model");
    expect(view.el.querySelector("app-stacked-bars")).toBeNull();
    expect(firstColumn(view.el)).toEqual(["model-b", "model-a", "model-c"]);
  });

  it("has no outcome columns when grouped by model", async () => {
    const view = await render();
    const header = view.el.querySelector("hx-data-table thead")!.textContent!;
    expect(header).not.toContain("Commits");
    expect(header).not.toContain("Per commit");
    expect(view.el.textContent).not.toContain("leave out sessions");
  });

  it("applies the what-if by Enter, through the submit button of the form", async () => {
    const view = await render();
    await type(view, "  model-x ");
    // jsdom has no implicit submission: Enter submits through the form's submit button.
    const form = input(view.el).form!;
    form.requestSubmit(form.querySelector<HTMLButtonElement>('button[type="submit"]'));
    await settle(view);
    expect(lastArgs["whatIf"]).toBe("model-x");
  });

  it("applies the what-if by Compare and resets it by Clear", async () => {
    const view = await render();
    await type(view, "model-x");
    button(view.el, "Compare").click();
    await settle(view);
    expect(lastArgs["whatIf"]).toBe("model-x");
    button(view.el, "Clear").click();
    await settle(view);
    expect(lastArgs["whatIf"]).toBeNull();
    expect(input(view.el).value).toBe("");
    expect(button(view.el, "Clear").disabled).toBe(true);
  });

  it("shows the error of an empty entry below the field until the entry changes", async () => {
    const view = await render();
    await type(view, "   ");
    button(view.el, "Compare").click();
    await settle(view);
    expect(input(view.el).getAttribute("aria-invalid")).toBe("true");
    expect(description(view.el)).toContain("Enter a model id prefix.");
    expect(lastArgs["whatIf"]).toBeNull();
    await type(view, "m");
    expect(input(view.el).getAttribute("aria-invalid")).toBeNull();
    expect(view.el.textContent).not.toContain("Enter a model id prefix.");
  });

  it("shows a model without a price below the field and keeps the cost table", async () => {
    const view = await render();
    await type(view, "nope");
    button(view.el, "Compare").click();
    await settle(view);
    expect(input(view.el).getAttribute("aria-invalid")).toBe("true");
    expect(description(view.el)).toContain("no price for the what-if model `nope`");
    expect(input(view.el).value).toBe("nope");
    expect(lastArgs["whatIf"]).toBeNull();
    expect(firstColumn(view.el)).toHaveLength(3);
    expect(button(view.el, "Clear").disabled).toBe(false);
    button(view.el, "Clear").click();
    await settle(view);
    expect(input(view.el).getAttribute("aria-invalid")).toBeNull();
    expect(input(view.el).value).toBe("");
  });

  it("leaves a failure that is not about the entry to the status of the view", async () => {
    failure = "cannot read the price table";
    const view = await render();
    await settle(view);
    expect(input(view.el).getAttribute("aria-invalid")).toBeNull();
    expect(view.el.textContent).not.toContain("cannot read the price table");
    expect(firstColumn(view.el)).not.toContain("model-a");
  });

  it("shows the without table with tildes, a total row, the notes and the warnings", async () => {
    withoutReport = report;
    const { el } = await render((w) => w.add("skill", "demo"));
    const table = el.querySelector(
      'hx-data-table[ariaLabel="What if removed"], hx-data-table:last-of-type',
    )!;
    const rows = [...table.querySelectorAll("tbody tr")].map((r) =>
      [...r.querySelectorAll("td")].map((c) => c.textContent!.trim()),
    );
    expect(rows).toEqual([
      ["demo", "skill", "2", "4", "~1.20 k", "~$0.50"],
      ["github", "mcp-server", "1", "3", "~300", "n/a"],
      ["Total", "", "", "7", "~1.50 k", "~$0.50"],
    ]);
    expect(el.textContent).toContain("Estimated: from listing sizes.");
    expect(el.textContent).toContain("`skill:gone` matched nothing installed");
  });
});

describe("Cost states and estimates", () => {
  beforeEach(() => {
    localStorage.clear();
    rows = baseRows;
    withoutReport = null;
    whatIfReport = null;
    pending = false;
    failure = "";
    TestBed.configureTestingModule({
      providers: [{ provide: Ipc, useClass: FakeIpc }, provideRouter([])],
    });
    TestBed.overrideComponent(Cost, {
      set: {
        imports: [HxDataTable, HxCell, HxField, HxSelect, HxInput, HxButton, HxChip],
        schemas: [NO_ERRORS_SCHEMA],
      },
    });
  });
  afterEach(() => TestBed.resetTestingModule());

  async function render(wait = true) {
    const fixture = TestBed.createComponent(Cost);
    fixture.detectChanges();
    if (wait) await fixture.whenStable();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  }

  const table = (el: HTMLElement) => el.querySelector("hx-data-table")!;

  it("shows the table as busy while loading, not as empty", async () => {
    pending = true;
    const el = await render(false);
    expect(table(el).querySelector('[aria-busy="true"]')).not.toBeNull();
    expect(table(el).textContent).not.toContain("No usage found");
  });

  it("names the next action when there is no usage and shows no total", async () => {
    rows = [];
    const el = await render();
    expect(table(el).textContent).toContain(
      "No usage found. Choose a longer period or other filters.",
    );
    expect(el.querySelector(".total")).toBeNull();
  });

  it("does not claim there is no usage after a failure", async () => {
    failure = "cannot read the price table";
    const el = await render();
    expect(table(el).textContent).toContain("Cost could not be loaded. Use Try again to load it.");
    expect(table(el).textContent).not.toContain("No usage found");
  });

  it("marks an estimated total", async () => {
    rows = [row({ estimated_usd: 2 })];
    const el = await render();
    expect(el.querySelector(".total .est")!.textContent).toBe("~$2.00");
  });

  it("leaves a measured total unmarked", async () => {
    rows = [row({ measured_usd: 2 })];
    const el = await render();
    expect(el.querySelector(".total")!.textContent).toContain("$2.00");
    expect(el.querySelector(".total .est")).toBeNull();
  });

  it("writes the what-if result with tildes, n/a for excluded rows and a Total row", async () => {
    whatIfReport = {
      target: "model-x",
      rows: [
        { model: "model-a", requests: 2, actual_usd: 3, what_if_usd: 1, excluded_requests: 0 },
        { model: "model-c", requests: 0, actual_usd: 0, what_if_usd: 0, excluded_requests: 3 },
      ],
      total: { model: "total", requests: 2, actual_usd: 3, what_if_usd: 1, excluded_requests: 3 },
    };
    const el = await render();
    const result = el.querySelectorAll("hx-data-table")[1];
    const cells = [...result.querySelectorAll("tbody tr")].map((r) =>
      [...r.querySelectorAll("td")].map((c) => c.textContent!.trim()),
    );
    expect(cells).toEqual([
      ["model-a", "2", "~$3.00", "~$1.00", "-~$2.00", "0"],
      ["model-c", "0", "n/a", "n/a", "n/a", "3"],
      ["Total", "2", "~$3.00", "~$1.00", "-~$2.00", "3"],
    ]);
    const marked = [...result.querySelectorAll("tbody .est")].map((s) => s.textContent!.trim());
    expect(marked).toHaveLength(6);
    expect(marked).not.toContain("n/a");
  });
});

describe("withoutViews", () => {
  it("puts the total last and writes n/a for a row without any price", () => {
    const views = withoutViews({
      rows: [],
      total: {
        requests: 2,
        tokens: { count: 5, measured: false },
        cost_usd: 0,
        unpriced_requests: 2,
      },
      notes: [],
      warnings: [],
    });
    expect(views).toHaveLength(1);
    expect(views[0]).toMatchObject({ item: "Total", costText: "n/a", tokens: 5 });
  });
});
