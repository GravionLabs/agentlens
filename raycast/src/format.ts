// The text of the values the commands show, in the form of the command line, following `money` and
// `session_money` in `crates/agentlens-cli/src/commands/cost.rs`: `~` marks a computed amount and
// `n/a` an unknown one, which is not 0.

import type { Tokens } from "./types";

export const NOT_AVAILABLE = "n/a";

function dollars(value: number): string {
  return `$${value.toFixed(2)}`;
}

/** What an amount is made of, as every row of a cost report has it. */
export interface Amount {
  measured_usd: number;
  estimated_usd: number;
  requests: number;
  unpriced_requests: number;
}

/**
 * The measured plus the estimated amount, `~` when a part is estimated. `n/a`, never `$0.00`, when
 * no request is priced, which includes no request at all.
 */
export function usd({ measured_usd, estimated_usd, requests, unpriced_requests }: Amount): string {
  if (requests === unpriced_requests) return NOT_AVAILABLE;
  const tilde = estimated_usd > 0 ? "~" : "";
  return `${tilde}${dollars(measured_usd + estimated_usd)}`;
}

/** A cost that has a price: `~` marks the part computed from the price table. */
export function cost(measuredUsd: number, estimatedUsd: number): string {
  if (estimatedUsd <= 0) return dollars(measuredUsd);
  const estimated = `~${dollars(estimatedUsd)}`;
  return measuredUsd > 0 ? `${dollars(measuredUsd)} + ${estimated}` : estimated;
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
