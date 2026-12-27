// @vitest-environment jsdom
import { type ComponentFixture, TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { HxField, HxSelect, HxTree, HxTreeNodeTemplate } from "@gravionlabs/helix-ui";
import { Ipc } from "../../core/ipc";
import { tokenFormat } from "../../core/token-format.service";
import type { CallNode, CallTree } from "../../core/types";
import { StatusStub } from "../../ui/status.testing";
import { CallTreeView } from "./call-tree";
import { CallTreeSession } from "./call-tree-session";
import { MAX_OPEN_CHILDREN, OPEN_DEPTH, treeNodes, treeRow } from "./call-tree-nodes";

const node = (values: Partial<CallNode> = {}): CallNode => ({
  agent_id: null,
  kind: "agent",
  role: "general-purpose",
  agent_type: "Explore",
  depth: 1,
  model: "claude-test-1",
  started_at: null,
  duration_ms: 4500,
  linked: true,
  requests: 2,
  input: 10,
  cache_read: 20,
  cache_write: 30,
  output: 40,
  measured: true,
  usd_measured: 1,
  usd_estimated: 0,
  unpriced_requests: 0,
  children: [],
  ...values,
});

let ids = 0;
/** A run with its own id and the given children. */
const run = (children: CallNode[] = [], values: Partial<CallNode> = {}) =>
  node({ agent_id: `a${++ids}`, children, ...values });
const many = (count: number, make: () => CallNode) => Array.from({ length: count }, make);
const tool = (name: string) =>
  node({ kind: "tool-calls", name, count: 3, failed: 1, model: null, duration_ms: 1000 });

const treeOf = (root: CallNode, values: Partial<CallTree> = {}): CallTree => ({
  source: "claude-code",
  session: "s1",
  thinned_from: null,
  root,
  ...values,
});
const main = (children: CallNode[]) => node({ kind: "main", role: "main", children });

let trees: Record<string, CallTree | string> = {};
let listed: string[] = [];

class FakeIpc extends Ipc {
  override async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    let data: unknown;
    if (command === "sessions") {
      data = listed.map((id) => ({
        source: "claude-code",
        id,
        project: "/home/me/work/demo",
        ended_at: "2026-10-01T12:00:00Z",
        requests: 3,
      }));
    } else {
      data = trees[String(args!["id"])];
      if (typeof data === "string") throw new Error(data);
    }
    return { schema_version: 2, data, warnings: 0, errors: [] } as T;
  }
}

async function settle(fixture: ComponentFixture<CallTreeView>) {
  for (let i = 0; i < 3; i++) {
    fixture.detectChanges();
    await fixture.whenStable();
  }
  fixture.detectChanges();
}

async function render() {
  const fixture = TestBed.createComponent(CallTreeView);
  await settle(fixture);
  const el = fixture.nativeElement as HTMLElement;
  document.body.appendChild(el);
  return { fixture, el };
}

const items = (el: HTMLElement) => [...el.querySelectorAll<HTMLElement>('[role="treeitem"]')];
/** The texts of a row, without the rows below it. */
const text = (item: HTMLElement) =>
  [...item.querySelectorAll(":scope > .hx-tree-node-content .row > span")]
    .map((span) => span.textContent!.trim())
    .join(" ");
const named = (el: HTMLElement, name: string) =>
  items(el).find((i) => i.querySelector(".hx-tree-node-label")!.textContent!.trim() === name)!;

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});
beforeEach(() => {
  tokenFormat.set("full");
  listed = ["s1"];
  trees = {};
  TestBed.configureTestingModule({
    providers: [{ provide: Ipc, useClass: FakeIpc }, CallTreeSession],
  });
  TestBed.overrideComponent(CallTreeView, {
    set: { imports: [StatusStub, HxField, HxSelect, HxTree, HxTreeNodeTemplate] },
  });
});
afterEach(() => {
  TestBed.resetTestingModule();
  document.body.innerHTML = "";
});

describe("call tree rows", () => {
  it("has the figures of a run, with ~ for estimates and n/a for missing data", () => {
    expect(treeRow(node()).figures).toMatchObject({
      model: "claude-test-1",
      requests: "2",
      tokens: "100",
      cost: "$1.00",
      duration: "4.5s",
    });
    const unknown = node({
      model: null,
      duration_ms: null,
      measured: false,
      usd_measured: 0,
      unpriced_requests: 2,
    });
    expect(treeRow(unknown).figures).toMatchObject({
      model: "n/a",
      tokens: "~100",
      cost: "n/a",
      duration: "n/a",
    });
    expect(treeRow(node({ usd_measured: 0, usd_estimated: 0.5 })).figures!.cost).toBe("~$0.50");
  });

  it("opens down to the depth limit and closes a node with too many children", () => {
    expect([OPEN_DEPTH, MAX_OPEN_CHILDREN]).toEqual([2, 50]);
    const deep = run([run([run([run()])])]);
    const full = run(many(MAX_OPEN_CHILDREN, () => run()));
    const over = run(many(MAX_OPEN_CHILDREN + 1, () => run()));
    const [root] = treeNodes(treeOf(main([deep, full, over, ...many(60, () => run())])));
    expect(root.expanded).toBe(true);
    const [first, second, third] = root.children!;
    expect(first.expanded).toBe(true);
    expect(first.children![0].expanded).toBe(true);
    expect(first.children![0].children![0].expanded).toBe(false);
    expect(second.expanded).toBe(true);
    expect(third.expanded).toBe(false);
  });

  it("has keys that are unique and hold the source and the session", () => {
    const root = main([run([tool("Read"), tool("Read")]), tool("Bash")]);
    const keys: string[] = [];
    const walk = (list: ReturnType<typeof treeNodes>) => {
      for (const n of list) {
        keys.push(n.key);
        walk(n.children ?? []);
      }
    };
    walk(treeNodes(treeOf(root)));
    expect(new Set(keys).size).toBe(keys.length);
    expect(keys.every((k) => k.startsWith("claude-code|s1|"))).toBe(true);
  });
});

describe("call tree view", () => {
  it("shows the figures in the rows and the detail rows with name and count", async () => {
    trees["s1"] = treeOf(
      main([
        run([], { kind: "forked-skill", role: "review", agent_type: "general-purpose" }),
        node({
          kind: "skill-load",
          name: "tdd",
          count: 1,
          tokens_estimated: 1200,
          duration_ms: null,
        }),
        node({ kind: "compaction", duration_ms: null }),
        tool("Bash"),
        node({ kind: "brand-new" as CallNode["kind"], duration_ms: null }),
      ]),
    );
    const { el } = await render();
    const rows = items(el).map(text);
    expect(rows).toEqual([
      "main claude-test-1 2 requests 100 tokens cost $1.00 duration 4.5s",
      "review forked skill claude-test-1 2 requests 100 tokens cost $1.00 duration 4.5s",
      "tdd skill load 1× ~1,200 tokens",
      "Compaction 1×",
      "Bash tool calls 3× 1 failed 1.0s",
      "brand-new",
    ]);
    expect(el.querySelector('[role="tree"]')!.getAttribute("aria-label")).toBe("Call tree");
    expect(el.textContent).not.toContain("No agent runs in this session.");
  });

  it("marks and explains a run with an unknown caller and says that a tree is thinned", async () => {
    trees["s1"] = treeOf(main([run([], { linked: false })]), { thinned_from: 1234 });
    const { el } = await render();
    expect(text(items(el)[1])).toContain("(caller unknown)");
    expect(el.textContent).toContain("“Caller unknown” means");
    expect(el.textContent!.replace(/\s+/g, " ")).toContain("Thinned from 1,234 to 2 nodes");
  });

  it("shows the root and says so for a session without agent runs", async () => {
    trees["s1"] = treeOf(main([tool("Bash")]));
    const { el } = await render();
    expect(items(el).length).toBe(2);
    expect(el.textContent).toContain("No agent runs in this session.");
    expect(el.textContent).not.toContain("“Caller unknown”");
    expect(el.textContent).not.toContain("Thinned from");
  });

  it("shows the empty state of the picker in a period without sessions", async () => {
    listed = [];
    const { el } = await render();
    expect(el.textContent).toContain("No sessions with requests for the selected filters.");
    expect(el.querySelector("hx-select")).toBeNull();
    expect(el.querySelector('[role="tree"]')).toBeNull();
  });

  it("chooses the newest session and gives a second one its own start state", async () => {
    listed = ["s1", "s2"];
    trees["s1"] = treeOf(main([run([tool("Read")], { agent_type: "one" })]));
    trees["s2"] = treeOf(main([run([tool("Read")], { agent_type: "two" })]), { session: "s2" });
    const { fixture, el } = await render();
    named(el, "one").querySelector<HTMLElement>(".hx-tree-node-toggle")!.click();
    fixture.detectChanges();
    expect(items(el).length).toBe(2);
    TestBed.inject(CallTreeSession).picked.set("claude-code|s2");
    await settle(fixture);
    expect(named(el, "two").getAttribute("aria-expanded")).toBe("true");
    expect(items(el).length).toBe(3);
  });

  it("shows an error of the backend with a retry that loads again", async () => {
    trees["s1"] = "session `s1` not found";
    const { fixture, el } = await render();
    expect(el.textContent).toContain("session `s1` not found");
    trees["s1"] = treeOf(main([]));
    el.querySelector<HTMLElement>("app-status button")!.click();
    await settle(fixture);
    expect(items(el).length).toBe(1);
  });

  it("opens and closes by keyboard and moves to a typed name", async () => {
    trees["s1"] = treeOf(main([run([tool("Read")], { agent_type: "planner" }), tool("Bash")]));
    const { fixture, el } = await render();
    const press = (key: string) => {
      (document.activeElement as HTMLElement).dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true }),
      );
      fixture.detectChanges();
    };
    items(el)[0].focus();
    press("p");
    const planner = named(el, "planner");
    expect(document.activeElement).toBe(planner);
    press("ArrowLeft");
    expect(planner.getAttribute("aria-expanded")).toBe("false");
    expect(items(el).length).toBe(3);
    press("ArrowRight");
    expect(planner.getAttribute("aria-expanded")).toBe("true");
    expect(items(el).length).toBe(4);
  });

  it("renders of 500 nodes only the visible rows, and opening a node only its children", async () => {
    // Depth 1: 4 runs, depth 2: 4 each, depth 3: 2 each with 3 runs below (closed), and one node
    // with 350 children (closed).
    const chain = () =>
      run(
        many(3, () => run()),
        { agent_type: "third" },
      );
    const second = () => run(many(2, chain));
    const first = () => run(many(4, second));
    const wide = run(
      many(500 - 2 - 4 * 37, () => run()),
      { agent_type: "wide" },
    );
    const root = main([...many(4, first), wide]);
    const size = (n: CallNode): number => n.children.reduce((s, c) => s + size(c), 1);
    expect(size(root)).toBeGreaterThanOrEqual(500);
    trees["s1"] = treeOf(root);
    const { fixture, el } = await render();
    // root, 4 first, 16 second, 32 third (closed), wide (closed)
    expect(items(el).length).toBe(1 + 4 + 16 + 32 + 1);
    const before = items(el).length;
    const toggle = async (name: string) => {
      named(el, name).querySelector<HTMLElement>(".hx-tree-node-toggle")!.click();
      await settle(fixture);
    };
    await toggle("third");
    expect(items(el).length).toBe(before + 3);
    await toggle("wide");
    expect(items(el).length).toBe(before + 3 + wide.children.length);
  });
});
