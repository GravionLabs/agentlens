import { describe, expect, it } from "vitest";
import { type Baseline, compare, elementKey, invalidEntries } from "../../e2e/baseline";

const baseline: Baseline = {
  "control a.row": { reason: "A row is told apart by its text.", found: { overview: [1, 0] } },
};
const found = (count: number) =>
  new Map(count ? [["control a.row", Array.from({ length: count }, (_, i) => `row ${i}`)]] : []);

describe("the baseline of the browser check", () => {
  it("allows the listed number of findings in its theme", () => {
    expect(compare("overview", "light", found(1), baseline)).toEqual([]);
    expect(compare("overview", "dark", found(0), baseline)).toEqual([]);
  });

  it("fails on a finding that is not listed, also in the other theme or on another screen", () => {
    expect(compare("overview", "light", found(2), baseline)[0]).toMatch(/^new: .*2, baseline 1/);
    expect(compare("overview", "dark", found(1), baseline)[0]).toMatch(/^new: .*1, baseline 0/);
    expect(compare("cost", "light", found(1), baseline)[0]).toMatch(/^new: /);
  });

  it("fails on a stale entry", () => {
    expect(compare("overview", "light", found(0), baseline)[0]).toMatch(/^stale: .*0, baseline 1/);
  });

  it("refuses an entry without a reason, a finding or a screen of the run", () => {
    expect(invalidEntries(baseline, ["overview"])).toEqual([]);
    expect(invalidEntries(baseline, ["cost"])).toEqual([
      'stale: "control a.row" names no screen of the run: overview',
    ]);
    expect(invalidEntries({ x: { reason: " ", found: {} } }, [])).toEqual([
      '"x" has no reason',
      '"x" lists no finding',
    ]);
  });

  it("keys a finding by its last step, without positions and generated numbers", () => {
    expect(elementKey("body > nav > a.row:nth-of-type(2)")).toBe("a.row");
    expect(elementKey("#hx-select-12")).toBe("#hx-select-N");
  });
});
