// @vitest-environment jsdom
import { TestBed } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import {
  compact,
  dateTime,
  day,
  exactTokens,
  fromPicker,
  timeOfDay,
  minutes,
  number,
  pathLabel,
  percent,
  shortDay,
  shortId,
  shortPath,
  sourceLabel,
  tokens,
  toPicker,
  usd,
} from "./format";
import { TimeZoneService } from "./time-zone.service";
import { tokenFormat } from "./token-format.service";

beforeAll(() => {
  TestBed.initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
});

function useZone(name: string): void {
  TestBed.resetTestingModule();
  TestBed.inject(TimeZoneService).set(name);
}

describe("format", () => {
  it("groups thousands and marks missing values as n/a", () => {
    expect(number(1234567)).toBe("1,234,567");
    expect(number(null)).toBe("n/a");
    expect(percent(null)).toBe("n/a");
    expect(minutes(undefined)).toBe("n/a");
  });

  it("marks estimates with a tilde", () => {
    expect(tokens(1500, true)).toBe("~1,500");
    expect(tokens(1500)).toBe("1,500");
    expect(usd(1603.954, true)).toBe("~$1,603.95");
    expect(usd(0.5)).toBe("$0.50");
  });

  it("shortens numbers for chart labels", () => {
    expect(compact(999)).toBe("999");
    expect(compact(1500)).toBe("1.5k");
    expect(compact(12_345)).toBe("12k");
    expect(compact(2_400_000)).toBe("2.4M");
  });

  it("formats rates, durations, days and ids", () => {
    useZone("UTC");
    expect(percent(0.3460207)).toBe("34.6%");
    expect(minutes(90_000)).toBe("1.5");
    expect(day("2026-10-02T09:00:00Z")).toBe("2026-10-02");
    expect(day(null)).toBe("-");
    expect(timeOfDay("2026-10-02T09:00:20.123Z")).toBe("09:00:20");
    expect(timeOfDay(null)).toBe("-");
    expect(shortId("0123456789")).toBe("01234567");
    expect(sourceLabel("vscode-copilot")).toBe("VS Code Copilot");
  });

  it("shortens paths to their last two segments and leaves other values alone", () => {
    expect(shortPath("/home/u/Source/gravionlabs/ariadne")).toBe("gravionlabs/ariadne");
    expect(shortPath("C:\\Users\\u\\repo\\app")).toBe("repo/app");
    expect(shortPath("/work")).toBe("/work");
    expect(shortPath(null)).toBe("-");
    expect(pathLabel("/home/u/a/b")).toBe("a/b");
    expect(pathLabel("claude-sonnet-5-5")).toBe("claude-sonnet-5-5");
    expect(pathLabel("#327")).toBe("#327");
  });
});

describe("tokens in rounded mode", () => {
  afterEach(() => tokenFormat.set("full"));

  it("rounds to two decimals with a unit", () => {
    tokenFormat.set("rounded");
    expect(tokens(999)).toBe("999");
    expect(tokens(1000)).toBe("1.00 k");
    expect(tokens(2114)).toBe("2.11 k");
    expect(tokens(999_999)).toBe("1.00 M");
    expect(tokens(1_000_000)).toBe("1.00 M");
    expect(tokens(1_549_999)).toBe("1.55 M");
    expect(tokens(3_200_000_000)).toBe("3.20 B");
    expect(tokens(999_999_999)).toBe("1.00 B");
  });

  it("rounds exact ties up and carries into the next unit", () => {
    tokenFormat.set("rounded");
    expect(tokens(1125)).toBe("1.13 k");
    expect(tokens(1005)).toBe("1.00 k");
    expect(tokens(-999_999)).toBe("-1.00 M");
  });

  it("gives the exact count for a tooltip only while rounded and at 1,000 or more", () => {
    expect(exactTokens(2_114_305)).toBeNull();
    tokenFormat.set("rounded");
    expect(exactTokens(2_114_305)).toBe("2,114,305");
    expect(exactTokens(-1500)).toBe("-1,500");
    expect(exactTokens(999)).toBeNull();
    expect(exactTokens(null)).toBeNull();
    expect(exactTokens(undefined)).toBeNull();
  });

  it("keeps sign, zero, estimates and missing values", () => {
    tokenFormat.set("rounded");
    expect(tokens(0)).toBe("0");
    expect(tokens(-1_550_000)).toBe("-1.55 M");
    expect(tokens(-5)).toBe("-5");
    expect(tokens(1_550_000, true)).toBe("~1.55 M");
    expect(tokens(null)).toBe("n/a");
    expect(tokens(undefined, true)).toBe("n/a");
  });

  it("leaves full mode unchanged", () => {
    expect(tokens(1_550_000)).toBe("1,550,000");
  });
});

describe("times and days in the chosen zone", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => useZone(""));

  it("is a day later east of UTC just before midnight", () => {
    useZone("Europe/Zurich");
    const at = "2026-10-01T22:30:05.123456789Z";
    expect(day(at)).toBe("2026-10-02");
    expect(timeOfDay(at)).toBe("00:30:05");
    expect(dateTime(at)).toBe("2026-10-02 00:30:05");
    expect(shortDay(at, new Date("2026-12-28T12:00:00Z"))).toBe("Oct 2");
  });

  it("is a day earlier west of UTC just after midnight", () => {
    useZone("America/Los_Angeles");
    const at = "2027-01-01T03:30:00Z";
    expect(day(at)).toBe("2026-12-31");
    expect(timeOfDay(at)).toBe("19:30:00");
    expect(shortDay(at, new Date("2027-03-01T12:00:00Z"))).toBe("Dec 31, 2026");
  });

  it("marks a missing or unreadable instant", () => {
    useZone("Europe/Zurich");
    for (const bad of [null, undefined, "", "never"]) {
      expect([day(bad), timeOfDay(bad), dateTime(bad)]).toEqual(["-", "-", "-"]);
    }
  });

  it("gives the picker the clock of the zone and reads it back", () => {
    useZone("Asia/Kolkata");
    const at = new Date("2026-10-01T20:00:00.250Z");
    const shown = toPicker(at);
    expect([shown.getDate(), shown.getHours(), shown.getMinutes()]).toEqual([2, 1, 30]);
    expect(fromPicker(shown).toISOString()).toBe(at.toISOString());
  });

  it("reads a picked clock time on the other side of a clock change", () => {
    useZone("America/Los_Angeles");
    // 2026-11-01 is the day the clocks go back there.
    expect(fromPicker(new Date(2026, 10, 1, 12, 0)).toISOString()).toBe("2026-11-01T20:00:00.000Z");
    expect(fromPicker(new Date(2026, 9, 31, 12, 0)).toISOString()).toBe("2026-10-31T19:00:00.000Z");
  });
});
