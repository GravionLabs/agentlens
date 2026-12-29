// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveService } from "./live.service";

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

describe("LiveService", () => {
  it("is 15 minutes at first and remembers the choice", () => {
    const live = new LiveService();
    expect(live.minutes()).toBe(15);
    live.set(30);
    expect(new LiveService().minutes()).toBe(30);
  });

  it.each(["", "7", "soon", "-5"])("takes 15 for the stored value %j", (stored) => {
    localStorage.setItem("agentlens.liveminutes", stored);
    expect(new LiveService().minutes()).toBe(15);
  });

  it("works without a storage", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    const live = new LiveService();
    live.set(60);
    expect(live.minutes()).toBe(60);
  });
});
