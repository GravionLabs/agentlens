/** What a {@link Poll} runs and tells. */
export interface PollTarget<T> {
  run(): Promise<T>;
  result(value: T): void;
  failure(error: unknown): void;
}

/** The part of `document` the schedule reads. */
export type Visibility = Pick<
  Document,
  "visibilityState" | "addEventListener" | "removeEventListener"
>;

/**
 * Runs a task again and again, `delayMs` after its last answer or failure, never two at a time.
 * Nothing is planned while the page is hidden; when it is visible again the task runs at once.
 */
export class Poll<T> {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private running = false;
  /** {@link now} was called during a run, whose answer is out of date. */
  private stale = false;
  private stopped = false;
  private readonly target: PollTarget<T>;
  private readonly delayMs: number;
  private readonly page: Visibility;

  constructor(target: PollTarget<T>, delayMs: number, page: Visibility = document) {
    this.target = target;
    this.delayMs = delayMs;
    this.page = page;
    page.addEventListener("visibilitychange", this.visibilityChanged);
  }

  /** Runs the task at once, or right after the run in progress, whose answer is then dropped. */
  now(): void {
    if (this.stopped) return;
    if (this.running) this.stale = true;
    else this.start();
  }

  /** Ends the schedule for good; an answer that arrives later changes nothing. */
  stop(): void {
    this.stopped = true;
    this.clear();
    this.page.removeEventListener("visibilitychange", this.visibilityChanged);
  }

  private readonly visibilityChanged = (): void => {
    if (this.hidden()) this.clear();
    else if (!this.running) this.start();
  };

  private hidden(): boolean {
    return this.page.visibilityState === "hidden";
  }

  private clear(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
  }

  private start(): void {
    this.clear();
    if (this.stopped || this.hidden()) return;
    this.running = true;
    this.stale = false;
    // A task that throws at once is a failed run like any other.
    void new Promise<T>((resolve) => resolve(this.target.run())).then(
      (value) => this.settle(() => this.target.result(value)),
      (error: unknown) => this.settle(() => this.target.failure(error)),
    );
  }

  private settle(report: () => void): void {
    this.running = false;
    if (this.stopped) return;
    if (this.stale) {
      this.start();
      return;
    }
    report();
    if (!this.hidden()) this.timer = setTimeout(() => this.start(), this.delayMs);
  }
}
