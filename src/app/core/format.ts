import { tokenFormat } from "./token-format.service";

/** `1,234`; `n/a` for a value a client does not record. */
export function number(n: number | null | undefined): string {
  if (n === null || n === undefined) return "n/a";
  return Math.round(n).toLocaleString("en-US");
}

/** A count the client may not record: `n/a` when unknown, `~3` when read from tool calls (at least that many). */
export function bound(count: number | null | undefined, measured: boolean): string {
  if (count === null || count === undefined) return "n/a";
  return measured ? number(count) : `~${number(count)}`;
}

/** Token counts: `~` marks an estimate, like the CLI. */
export function tokens(n: number | null | undefined, estimated = false): string {
  if (n === null || n === undefined) return "n/a";
  const text = tokenFormat() === "rounded" ? rounded(n) : number(n);
  return (estimated ? "~" : "") + text;
}

const UNITS: [number, string][] = [
  [1e3, "k"],
  [1e6, "M"],
  [1e9, "B"],
];

/** `2.11 k`, `1.55 M`, `3.20 B`; below 1,000 the number as it is. */
function rounded(n: number): string {
  const abs = Math.abs(n);
  if (abs < 1e3) return number(n);
  let i = UNITS.length - 1;
  while (i > 0 && abs < UNITS[i][0]) i--;
  let value = (abs / UNITS[i][0]).toFixed(2);
  if (Number(value) >= 1000 && i < UNITS.length - 1) {
    i++;
    value = (abs / UNITS[i][0]).toFixed(2);
  }
  return `${n < 0 ? "-" : ""}${value} ${UNITS[i][1]}`;
}

/** The exact count for a tooltip while token counts are rounded; `null` when nothing is hidden. */
export function exactTokens(n: number | null | undefined): string | null {
  if (n === null || n === undefined) return null;
  return tokenFormat() === "rounded" && Math.abs(n) >= 1e3 ? number(n) : null;
}

/** `12.3M`, `4.5k` for chart labels. */
export function compact(n: number): string {
  const abs = Math.abs(n);
  if (abs >= 1e9) return `${(n / 1e9).toFixed(abs >= 1e10 ? 0 : 1)}B`;
  if (abs >= 1e6) return `${(n / 1e6).toFixed(abs >= 1e7 ? 0 : 1)}M`;
  if (abs >= 1e3) return `${(n / 1e3).toFixed(abs >= 1e4 ? 0 : 1)}k`;
  return String(Math.round(n));
}

export function usd(v: number | null | undefined, estimated = false): string {
  if (v === null || v === undefined) return "n/a";
  return `${estimated ? "~" : ""}$${v.toLocaleString("en-US", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
}

export function percent(v: number | null | undefined, digits = 1): string {
  if (v === null || v === undefined) return "n/a";
  return `${(v * 100).toFixed(digits)}%`;
}

/** A memory size in binary units as the CLI prints it (`512 B`, `500.0 MiB`, `1.5 GiB`). */
export function memory(bytes: number, estimated = false): string {
  let text = `${bytes} B`;
  if (bytes >= 1024) {
    let value = bytes / 1024;
    let unit = "KiB";
    for (const next of ["MiB", "GiB", "TiB"]) {
      // What would print as `1024.0` belongs to the next unit.
      if (value < 1023.95) break;
      value /= 1024;
      unit = next;
    }
    text = `${value.toFixed(1)} ${unit}`;
  }
  return estimated ? `~${text}` : text;
}

/** A CPU time as the CLI prints it: `4.5s`, `3m05s`, `1h02m`. */
export function cpuTime(ms: number, estimated = false): string {
  // Tenths of a second, so that rounding carries into the minutes.
  const tenths = Math.floor((ms + 50) / 100);
  const s = Math.floor(tenths / 10);
  const two = (n: number) => String(n).padStart(2, "0");
  const text =
    s >= 3600
      ? `${Math.floor(s / 3600)}h${two(Math.floor((s % 3600) / 60))}m`
      : s >= 60
        ? `${Math.floor(s / 60)}m${two(s % 60)}s`
        : `${s}.${tenths % 10}s`;
  return estimated ? `~${text}` : text;
}

export function minutes(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return "n/a";
  return (ms / 60_000).toFixed(1);
}

export function seconds(ms: number): string {
  return (ms / 1000).toFixed(1);
}

/** The date part of an RFC 3339 instant, or `-`. */
export function day(ts: string | null | undefined): string {
  return ts ? ts.slice(0, 10) : "-";
}

export function shortId(id: string): string {
  return id.length > 8 ? id.slice(0, 8) : id;
}

export function sourceLabel(id: string): string {
  switch (id) {
    case "claude-code":
      return "Claude Code";
    case "opencode":
      return "OpenCode";
    case "copilot-cli":
      return "Copilot CLI";
    case "vscode-copilot":
      return "VS Code Copilot";
    default:
      return id;
  }
}

/** The last two segments of a path (`gravionlabs/ariadne`); the full path belongs in a tooltip. */
export function shortPath(path: string | null | undefined): string {
  if (!path) return "-";
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length <= 2 ? path : parts.slice(-2).join("/");
}

/** Shortens values that are paths and leaves everything else (model names, issue numbers) as it is. */
export function pathLabel(value: string): string {
  return value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value) ? shortPath(value) : value;
}

/** The time of day (UTC) of an RFC 3339 instant, or `-`. */
export function timeOfDay(ts: string | null | undefined): string {
  return ts && ts.length >= 19 ? ts.slice(11, 19) : "-";
}
