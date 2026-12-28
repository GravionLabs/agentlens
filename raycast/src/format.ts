// The text of the values the commands show, in the form of the command line (`n/a` is unknown, not 0).

import type { Tokens } from "./types";

export const NOT_AVAILABLE = "n/a";

export function usd(value: number): string {
  return `$${value.toFixed(2)}`;
}

/** A cost that has a price: `~` marks the part computed from the price table. */
export function cost(measuredUsd: number, estimatedUsd: number): string {
  if (estimatedUsd <= 0) return usd(measuredUsd);
  const estimated = `~${usd(estimatedUsd)}`;
  return measuredUsd > 0 ? `${usd(measuredUsd)} + ${estimated}` : estimated;
}

export function count(value: number): string {
  return value.toLocaleString("en-US");
}

export function duration(ms: number | null): string {
  if (ms === null) return NOT_AVAILABLE;
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 60) return `${minutes}m`;
  return `${Math.floor(minutes / 60)}h${String(minutes % 60).padStart(2, "0")}m`;
}

/** `YYYY-MM-DD HH:MM` in the time zone of the machine. */
export function localTime(instant: string | null): string {
  if (instant === null) return NOT_AVAILABLE;
  const date = new Date(instant);
  if (Number.isNaN(date.getTime())) return NOT_AVAILABLE;
  const two = (value: number) => String(value).padStart(2, "0");
  const day = `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  return `${day} ${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** A token count as the application shows it in full: `~` marks an estimate, null is unknown. */
export function tokens(value: Tokens | null): string {
  if (value === null) return NOT_AVAILABLE;
  return `${value.measured ? "" : "~"}${count(Math.round(value.count))}`;
}
