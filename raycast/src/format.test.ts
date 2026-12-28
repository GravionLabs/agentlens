import { describe, expect, it } from "vitest";
import { type Amount, usd } from "./format";

const amount = (
  measured_usd: number,
  estimated_usd: number,
  requests = 3,
  unpriced = 0,
): Amount => ({
  measured_usd,
  estimated_usd,
  requests,
  unpriced_requests: unpriced,
});

describe("usd", () => {
  it.each<[string, Amount, string]>([
    ["a measured amount", amount(4.2, 0), "$4.20"],
    ["an estimated amount", amount(0, 4.2), "~$4.20"],
    ["a mix as its sum", amount(1.5, 2), "~$3.50"],
    ["priced requests that cost nothing", amount(0, 0), "$0.00"],
    ["a period that is partly priced", amount(0, 1, 3, 2), "~$1.00"],
    ["no priced request", amount(0, 0, 3, 3), "n/a"],
    ["no request at all", amount(0, 0, 0, 0), "n/a"],
  ])("shows %s", (_name, value, text) => {
    expect(usd(value)).toBe(text);
  });
});
