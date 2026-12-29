// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Poll, type Visibility } from "./poll";

class Page {
  visibilityState: DocumentVisibilityState = "visible";
  readonly listeners = new Set<() => void>();
  addEventListener = (_: string, listener: () => void) => void this.listeners.add(listener);
  removeEventListener = (_: string, listener: () => void) => void this.listeners.delete(listener);
  show(state: DocumentVisibilityState): void {
    this.visibilityState = state;
    this.listeners.forEach((listener) => listener());
  }
}

/** A poll whose runs are answered by hand. */
function setup() {
  const page = new Page();
  const runs: { resolve: (v: number) => void; reject: (e: unknown) => void }[] = [];
  const seen: unknown[] = [];
  const poll = new Poll<number>(
    {
      run: () => new Promise<number>((resolve, reject) => runs.push({ resolve, reject })),
      result: (value) => seen.push(value),
      failure: (error) => seen.push(error),
    },
    15_000,
    page as unknown as Visibility,
  );
  return { page, runs, seen, poll };
}

const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("Poll", () => {
  it("runs again 15 seconds after the answer, never two at a time", async () => {
    const { runs, seen, poll } = setup();
    poll.now();
    expect(runs).toHaveLength(1);
    await wait(60_000);
    expect(runs).toHaveLength(1);
    runs[0].resolve(1);
    await wait(14_999);
    expect(runs).toHaveLength(1);
    await wait(1);
    expect(runs).toHaveLength(2);
    expect(seen).toEqual([1]);
  });

  it("goes on after a failure, also of a task that throws", async () => {
    const { runs, seen, poll } = setup();
    poll.now();
    runs[0].reject("broken");
    await wait(15_000);
    expect(seen).toEqual(["broken"]);
    expect(runs).toHaveLength(2);

    const failure = vi.fn();
    const throwing = new Poll(
      {
        run: () => {
          throw new Error("no");
        },
        result: vi.fn(),
        failure,
      },
      1000,
      new Page() as unknown as Visibility,
    );
    throwing.now();
    await wait(1000);
    expect(failure).toHaveBeenCalledTimes(2);
    throwing.stop();
  });

  it("runs at once on demand and drops the answer of the run that was in progress", async () => {
    const { runs, seen, poll } = setup();
    poll.now();
    runs[0].resolve(1);
    await wait(5_000);
    poll.now();
    expect(runs).toHaveLength(2);
    poll.now();
    poll.now();
    expect(runs).toHaveLength(2);
    runs[1].resolve(2);
    await wait(0);
    expect(runs).toHaveLength(3);
    runs[2].resolve(3);
    await wait(0);
    expect(seen).toEqual([1, 3]);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("pauses while the page is hidden and runs at once when it is visible again", async () => {
    const { page, runs, poll } = setup();
    poll.now();
    runs[0].resolve(1);
    await wait(0);
    page.show("hidden");
    expect(vi.getTimerCount()).toBe(0);
    await wait(60_000);
    expect(runs).toHaveLength(1);
    page.show("visible");
    expect(runs).toHaveLength(2);
  });

  it("keeps the answer that arrives while hidden and leaves no timer", async () => {
    const { page, runs, seen, poll } = setup();
    poll.now();
    page.show("hidden");
    runs[0].resolve(1);
    await wait(0);
    expect(seen).toEqual([1]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("does not start a second run when the page is visible again during one", () => {
    const { page, runs, poll } = setup();
    poll.now();
    page.show("hidden");
    page.show("visible");
    expect(runs).toHaveLength(1);
  });

  it("waits for a page that is hidden from the start", () => {
    const { page, runs, poll } = setup();
    page.visibilityState = "hidden";
    poll.now();
    expect(runs).toHaveLength(0);
    page.show("visible");
    expect(runs).toHaveLength(1);
  });

  it("stops: no timer, no listener, and a late answer changes nothing", async () => {
    const { page, runs, seen, poll } = setup();
    poll.now();
    poll.now();
    poll.stop();
    runs[0].resolve(1);
    await wait(60_000);
    poll.now();
    expect(runs).toHaveLength(1);
    expect(seen).toEqual([]);
    expect(vi.getTimerCount()).toBe(0);
    expect(page.listeners.size).toBe(0);
  });
});
