import { readFile } from "node:fs/promises";
import { describe, expect, it } from "vitest";
import {
  filterOptions,
  isPeriod,
  NO_FILTERS,
  overhead,
  sectionTitle,
  skillsArguments,
  unusedArguments,
  unusedEntries,
  usedSkills,
} from "./skills";
import type { SkillReport, SkillStats, UnusedReport } from "./types";

async function sample(name: string) {
  const url = new URL(`../../src/app/core/samples/${name}.json`, import.meta.url);
  return JSON.parse(await readFile(url, "utf8")).data;
}

const skillReport = async (): Promise<SkillReport> => (await sample("skills")).report;
const unusedReport = (): Promise<UnusedReport> => sample("unused");

function skill(name: string, parts: Partial<SkillStats> = {}): SkillStats {
  const zero = { count: 0, measured: true };
  return {
    name,
    clients: [],
    invocations: 1,
    file_uses: 0,
    sessions: 1,
    projects: [],
    last_used: null,
    load: zero,
    carry: { tokens: zero },
    baseline: { tokens: zero },
    ...parts,
  };
}

const measured = (count: number) => ({ count, measured: true });
const estimated = (count: number) => ({ count, measured: false });

describe("overhead", () => {
  const parts = {
    baseline: { tokens: measured(1) },
    load: measured(20),
    carry: { tokens: measured(300) },
  };

  it("adds baseline, load and carry", () => {
    expect(overhead(skill("a", parts))).toEqual({ count: 321, measured: true });
  });

  it.each([
    ["baseline", { baseline: { tokens: estimated(1) } }],
    ["load", { load: estimated(20) }],
    ["carry", { carry: { tokens: estimated(300) } }],
  ])("is estimated when the %s is", (_, part) => {
    expect(overhead(skill("a", { ...parts, ...part }))).toEqual({ count: 321, measured: false });
  });
});

describe("usedSkills", () => {
  it("sorts by overhead, then by name, and leaves out a skill without a use", () => {
    const entries = usedSkills([
      skill("b", { load: measured(5) }),
      skill("idle", { invocations: 0, load: measured(100) }),
      skill("c", { load: measured(9) }),
      skill("a", { load: measured(5) }),
      skill("files", { invocations: 0, file_uses: 2 }),
    ]);
    expect(entries.map((entry) => entry.name)).toEqual(["c", "a", "b", "files"]);
    expect(entries[3].accessories).toEqual(["2 uses", "0 tokens"]);
  });

  it("shows the parts of the overhead, the sessions, projects and last use", async () => {
    const entry = usedSkills((await skillReport()).skills).find(
      ({ name }) => name === "demo-skill",
    );
    const details = Object.fromEntries(entry!.details.map(({ label, value }) => [label, value]));
    expect(details).toMatchObject({ Sessions: "1", Projects: "/work/demo" });
    expect(details["Last Used"]).toMatch(/^2026-07-1\d \d\d:\d\d$/);
    expect(Object.keys(details)).toEqual([
      "Baseline",
      "Load",
      "Carry",
      "Overhead",
      "Sessions",
      "Projects",
      "Last Used",
    ]);
  });

  it("marks an estimate with a tilde and groups the thousands", () => {
    const [entry] = usedSkills([skill("a", { load: estimated(12345) })]);
    expect(entry.accessories).toEqual(["1 use", "~12,345 tokens"]);
  });

  it("is empty without skills", () => {
    expect(usedSkills([])).toEqual([]);
  });
});

describe("unusedEntries", () => {
  it("shows kind, project and the estimated idle cost", async () => {
    const [item] = (await unusedReport()).items;
    expect(unusedEntries([item])[0]).toMatchObject({
      name: "demo",
      accessories: ["skill", "n/a", "~18 tokens"],
    });
  });

  it("shows n/a for an unknown idle cost", async () => {
    const [item] = (await unusedReport()).items;
    const [entry] = unusedEntries([{ ...item, kind: "mcp-server", overhead_tokens: null }]);
    expect(entry.accessories).toEqual(["mcp-server", "n/a", "n/a"]);
    expect(entry.details).toContainEqual({ label: "Idle Cost", value: "n/a" });
  });

  it("gives items that differ only in their clients their own ids", async () => {
    const [item] = (await unusedReport()).items;
    const ids = unusedEntries([
      { ...item, clients: ["claude-code"] },
      { ...item, clients: ["opencode"] },
    ]).map((entry) => entry.id);
    expect(new Set(ids).size).toBe(2);
  });

  it("numbers the id of an item that repeats", async () => {
    const [item] = (await unusedReport()).items;
    const [first, second] = unusedEntries([item, item]);
    expect(second.id).toBe(`${first.id}#2`);
  });
});

describe("arguments", () => {
  it("asks both commands for the period", () => {
    expect(skillsArguments("7d", NO_FILTERS)).toEqual(["skills", "--since", "7d"]);
    expect(unusedArguments("30d", NO_FILTERS)).toEqual(["unused", "--days", "30"]);
  });

  it("passes source and project to both commands", () => {
    const filters = { source: "opencode", project: "/work/demo" };
    const flags = ["--source", "opencode", "--project", "/work/demo"];
    expect(skillsArguments("30d", filters)).toEqual(["skills", "--since", "30d", ...flags]);
    expect(unusedArguments("7d", filters)).toEqual(["unused", "--days", "7", ...flags]);
  });

  it("knows the two periods only", () => {
    expect(["7d", "30d", "today"].filter(isPeriod)).toEqual(["7d", "30d"]);
  });
});

describe("filters", () => {
  it("names the active filters in a section title", () => {
    expect(sectionTitle("Skills", NO_FILTERS)).toBe("Skills");
    expect(sectionTitle("Unused", { source: "opencode", project: "/work/demo" })).toBe(
      "Unused · opencode · /work/demo",
    );
  });

  it("offers each source and project of both reports once", async () => {
    const skills = (await skillReport()).skills;
    const items = (await unusedReport()).items;
    const options = filterOptions(skills, items, NO_FILTERS);
    expect(options.sources).toEqual(["claude-code", "copilot-cli", "opencode", "vscode-copilot"]);
    expect(options.projects).toEqual(["/work/demo"]);
  });

  it("keeps a chosen value that the reports no longer have", () => {
    expect(filterOptions([], [], { source: "opencode", project: "/gone" })).toEqual({
      sources: ["opencode"],
      projects: ["/gone"],
    });
  });
});
