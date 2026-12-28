// How the extension shows amounts, following the rule of the CLI (`money` and `session_money` in
// `crates/agentlens-cli/src/commands/cost.rs`): `~` marks a computed amount, `n/a` an unknown one.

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
  if (requests === unpriced_requests) return "n/a";
  const tilde = estimated_usd > 0 ? "~" : "";
  return `${tilde}$${(measured_usd + estimated_usd).toFixed(2)}`;
}
