import { type Amount, usd } from "./format";
import type { CostReport, SessionCost, SourceId } from "./types";

/** The reports of one successful refresh. */
export interface CostSnapshot {
  /** `cost --by session` since local midnight. */
  today: CostReport;
  week: CostReport;
  month: CostReport;
  /** Milliseconds since the epoch. */
  updatedAt: number;
}

/** Why the last refresh failed, in the texts of the shared error view. */
export interface Failure {
  title: string;
  message: string;
  stderr: string;
}

export interface CostMenu {
  /** The title in the menu bar. */
  title: string;
  /** Set when the last refresh failed and the figures are those of an earlier one. */
  stale?: string;
  /** The period lines, with the source and premium request lines under Today. */
  lines: string[];
  updated?: string;
  /** Set when a refresh failed and there is no earlier value. */
  error?: Failure;
}

const SOURCE_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  opencode: "OpenCode",
  "copilot-cli": "Copilot CLI",
  "vscode-copilot": "VS Code Copilot",
};

/**
 * The arguments of the three runs of a refresh: today, 7 days, 30 days. Today starts at local
 * midnight, passed as an instant because the CLI reads a bare date as UTC.
 */
export function costRuns(now: Date) {
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate()).toISOString();
  return [
    ["cost", "--by", "session", "--since", midnight],
    ["cost", "--since", "7d"],
    ["cost", "--since", "30d"],
  ] as const;
}

/** What the menu shows for the cached figures and the outcome of the last refresh. */
export function costMenu(
  snapshot: CostSnapshot | undefined,
  failure: Failure | undefined,
  now: Date,
): CostMenu {
  if (!snapshot) {
    return failure ? { title: "n/a", lines: [], error: failure } : { title: "…", lines: [] };
  }
  const { today, week, month } = snapshot;
  const time = clock(new Date(snapshot.updatedAt), now);
  const premium = today.total.premium_requests;
  return {
    title: `${usd(today.total)}${failure ? "*" : ""}`,
    stale: failure && `Stale: last updated ${time} (${failure.message})`,
    lines: [
      `Today: ${usd(today.total)}`,
      ...sourceLines(today.sessions ?? []),
      ...(premium > 0 ? [`Copilot premium requests today: ${premium.toFixed(1)}`] : []),
      `Last 7 days: ${usd(week.total)}`,
      `Last 30 days: ${usd(month.total)}`,
    ],
    updated: `Updated ${time}`,
  };
}

/** One line per source of the sessions: the sum of their amounts. */
function sourceLines(sessions: SessionCost[]): string[] {
  const sums = new Map<SourceId, Amount>();
  for (const session of sessions) {
    const sum = sums.get(session.source);
    sums.set(session.source, {
      measured_usd: (sum?.measured_usd ?? 0) + session.measured_usd,
      estimated_usd: (sum?.estimated_usd ?? 0) + session.estimated_usd,
      requests: (sum?.requests ?? 0) + session.requests,
      unpriced_requests: (sum?.unpriced_requests ?? 0) + session.unpriced_requests,
    });
  }
  return [...sums].map(([source, sum]) => `    ${SOURCE_NAMES[source] ?? source}: ${usd(sum)}`);
}

/** `14:05` in local time, with the date in front for another day. */
function clock(time: Date, now: Date): string {
  const two = (value: number) => String(value).padStart(2, "0");
  const hours = `${two(time.getHours())}:${two(time.getMinutes())}`;
  if (time.toDateString() === now.toDateString()) return hours;
  return `${time.getFullYear()}-${two(time.getMonth() + 1)}-${two(time.getDate())} ${hours}`;
}
