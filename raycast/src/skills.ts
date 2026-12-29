// What the command "Skill Usage" shows, computed from the reports of `skills` and `unused`.

import { count, localTime, NOT_AVAILABLE, tokens } from "./format";
import type { DetailRow } from "./sessions";
import type { SkillStats, SourceId, Tokens, UnusedItem } from "./types";

export const PERIODS = {
  "7d": { title: "Last 7 days", days: "7" },
  "30d": { title: "Last 30 days", days: "30" },
} as const;

export type Period = keyof typeof PERIODS;

export function isPeriod(value: string): value is Period {
  return Object.hasOwn(PERIODS, value);
}

export interface Filters {
  source: SourceId | null;
  project: string | null;
}

export const NO_FILTERS: Filters = { source: null, project: null };

export function skillsArguments(period: Period, filters: Filters): ["skills", ...string[]] {
  return ["skills", "--since", period, ...filterArguments(filters)];
}

export function unusedArguments(period: Period, filters: Filters): ["unused", ...string[]] {
  return ["unused", "--days", PERIODS[period].days, ...filterArguments(filters)];
}

function filterArguments({ source, project }: Filters): string[] {
  return [
    ...(source === null ? [] : ["--source", source]),
    ...(project === null ? [] : ["--project", project]),
  ];
}

export function sectionTitle(name: string, { source, project }: Filters): string {
  return [name, source, project].filter(Boolean).join(" · ");
}

/** The sources and projects to filter by: those of the unfiltered reports and the chosen ones. */
export function filterOptions(
  skills: readonly SkillStats[],
  unused: readonly UnusedItem[],
  active: Filters,
): { sources: SourceId[]; projects: string[] } {
  const sources = [...skills, ...unused].flatMap((entry) => entry.clients);
  const projects = [
    ...skills.flatMap((skill) => skill.projects),
    ...unused.flatMap((item) => item.project ?? []),
  ];
  return {
    sources: [...new Set([...sources, ...(active.source === null ? [] : [active.source])])].sort(),
    projects: [
      ...new Set([...projects, ...(active.project === null ? [] : [active.project])]),
    ].sort(),
  };
}

/** Baseline, load and carry (`docs/guide/analyses.md`); measured only when all three are. */
export function overhead({ baseline, load, carry }: SkillStats): Tokens {
  const parts = [baseline.tokens, load, carry.tokens];
  return {
    count: parts.reduce((sum, part) => sum + part.count, 0),
    measured: parts.every((part) => part.measured),
  };
}

export interface ListEntry {
  id: string;
  name: string;
  accessories: string[];
  keywords: string[];
  details: DetailRow[];
}

/** The skills with a use, the largest overhead first, then by name. */
export function usedSkills(skills: readonly SkillStats[]): ListEntry[] {
  return skills
    .filter((skill) => uses(skill) > 0)
    .sort(
      (a, b) =>
        overhead(b).count - overhead(a).count || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0),
    )
    .map(skillEntry);
}

function uses(skill: SkillStats): number {
  return skill.invocations + skill.file_uses;
}

function skillEntry(skill: SkillStats): ListEntry {
  const total = tokens(overhead(skill));
  const used = uses(skill);
  return {
    id: `skill:${skill.name}`,
    name: skill.name,
    accessories: [`${count(used)} ${used === 1 ? "use" : "uses"}`, `${total} tokens`],
    keywords: skill.projects,
    details: [
      { label: "Baseline", value: tokens(skill.baseline.tokens) },
      { label: "Load", value: tokens(skill.load) },
      { label: "Carry", value: tokens(skill.carry.tokens) },
      { label: "Overhead", value: total },
      { label: "Sessions", value: count(skill.sessions) },
      { label: "Projects", value: skill.projects.join(", ") || NOT_AVAILABLE },
      { label: "Last Used", value: localTime(skill.last_used) },
    ],
  };
}

/** An entry per item; a repeated id gets a number, as the list needs each one to be unique. */
export function unusedEntries(items: readonly UnusedItem[]): ListEntry[] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const entry = unusedEntry(item);
    const nth = (seen.get(entry.id) ?? 0) + 1;
    seen.set(entry.id, nth);
    return nth === 1 ? entry : { ...entry, id: `${entry.id}#${nth}` };
  });
}

function unusedEntry(item: UnusedItem): ListEntry {
  const project = item.project ?? NOT_AVAILABLE;
  const idle = tokens(item.overhead_tokens);
  return {
    // Each client configuration has its own item, so the clients are part of the id.
    id: `unused:${item.kind}:${item.name}:${item.project ?? ""}:${item.clients.join(",")}`,
    name: item.name,
    accessories: [item.kind, project, idle === NOT_AVAILABLE ? idle : `${idle} tokens`],
    keywords: [item.kind, ...(item.project ? [item.project] : [])],
    details: [
      { label: "Kind", value: item.kind },
      { label: "Name", value: item.name },
      { label: "Project", value: project },
      { label: "Idle Cost", value: idle },
    ],
  };
}
