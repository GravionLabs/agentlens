// What the command "Sessions by Cost" shows, computed from the report of `cost --by session`.

import { cost, count, duration, localTime, NOT_AVAILABLE } from "./format";
import type { SessionCost, SourceId } from "./types";

export const PERIODS = {
  today: { title: "Today", empty: "No sessions today" },
  "7d": { title: "Last 7 days", empty: "No sessions in the last 7 days" },
  "30d": { title: "Last 30 days", empty: "No sessions in the last 30 days" },
} as const;

export type Period = keyof typeof PERIODS;

export function isPeriod(value: string): value is Period {
  return Object.hasOwn(PERIODS, value);
}

/** The value of `--since`: for today the instant of local midnight, else the relative period. */
export function sinceArgument(period: Period, now: Date): string {
  if (period !== "today") return period;
  return new Date(now.getFullYear(), now.getMonth(), now.getDate()).toISOString();
}

export interface DetailRow {
  label: string;
  value: string;
}

export interface SessionItem {
  id: string;
  session: string;
  source: SourceId;
  project: string | null;
  issue: string | null;
  title: string;
  accessories: string[];
  keywords: string[];
  details: DetailRow[];
}

export function sessionItem(session: SessionCost): SessionItem {
  const { source, project, issue } = session;
  const folder = project?.split(/[/\\]/).filter(Boolean).at(-1);
  const known = session.requests > session.unpriced_requests;
  const total = session.measured_usd + session.estimated_usd;
  const costText = known ? cost(session.measured_usd, session.estimated_usd) : NOT_AVAILABLE;
  const share =
    known && total > 0 ? `${Math.round((session.subagent_usd / total) * 100)}%` : NOT_AVAILABLE;
  // Figures of the whole session belong to the period in which it ends.
  const ended = session.ended_in_period !== false;
  const durationText = ended ? duration(session.duration_ms) : NOT_AVAILABLE;
  const pricedAs = [...new Set(Object.values(session.priced_as ?? {}))].sort();

  return {
    id: `${source}:${session.session}`,
    session: session.session,
    source,
    project,
    issue,
    title: folder ?? session.session,
    accessories: [source, ...(issue ? [issue] : []), durationText, costText],
    keywords: [project, folder, issue].filter((word): word is string => Boolean(word)),
    details: [
      { label: "Project", value: project ?? NOT_AVAILABLE },
      { label: "Source", value: source },
      { label: "Issue", value: issue ?? NOT_AVAILABLE },
      { label: "Started", value: localTime(session.started_at) },
      { label: "Duration", value: durationText },
      { label: "Cost", value: costText },
      ...(pricedAs.length ? [{ label: "Priced As", value: pricedAs.join(", ") }] : []),
      { label: "Subagent Share", value: share },
      { label: "Requests", value: count(session.requests) },
      { label: "Main-Thread Requests", value: count(session.main_requests) },
      { label: "Peak Context", value: ended ? count(session.peak_context) : NOT_AVAILABLE },
      { label: "Input", value: count(session.input) },
      { label: "Output", value: count(session.output) },
      { label: "Cache Read", value: count(session.cache_read) },
      { label: "Cache Write", value: count(session.cache_write) },
      { label: "Models", value: session.models.join(", ") || NOT_AVAILABLE },
    ],
  };
}

export function sourcesOf(sessions: readonly SessionCost[]): SourceId[] {
  return [...new Set(sessions.map((session) => session.source))].sort();
}

/**
 * The sessions of `source`, in the order of the report. A source without a session in these rows,
 * for example one chosen in another period, filters nothing.
 */
export function filterBySource(
  sessions: readonly SessionCost[],
  source: SourceId | null,
): { source: SourceId | null; sessions: readonly SessionCost[] } {
  const rows = sessions.filter((session) => session.source === source);
  return rows.length ? { source, sessions: rows } : { source: null, sessions };
}

/** The issue page on GitHub; undefined when the remote is not on GitHub or there is no issue. */
export function githubIssueUrl(remote: string, issue: string | null): string | undefined {
  const repository =
    /^(?:git@github\.com:|https:\/\/github\.com\/)([\w.-]+\/[\w.-]+?)(?:\.git)?\/?$/
      .exec(remote.trim())
      ?.at(1);
  const number = /^#(\d+)$/.exec(issue ?? "")?.at(1);
  if (!repository || !number || repository.split("/").some((part) => /^\.+$/.test(part))) return;
  return `https://github.com/${repository}/issues/${number}`;
}
