import { Injectable, signal } from "@angular/core";

const KEY = "agentlens.liveminutes";

/** The windows the Live view offers, in minutes. */
export const LIVE_MINUTES: readonly number[] = [5, 15, 30, 60];
const DEFAULT = 15;

function valid(minutes: number): number {
  return LIVE_MINUTES.includes(minutes) ? minutes : DEFAULT;
}

function read(): number {
  try {
    return valid(Number(localStorage.getItem(KEY)));
  } catch {
    return DEFAULT;
  }
}

/** The setting "Live view: minutes", remembered between runs when the storage allows it. */
@Injectable({ providedIn: "root" })
export class LiveService {
  readonly minutes = signal(read());

  set(minutes: number): void {
    this.minutes.set(valid(minutes));
    try {
      localStorage.setItem(KEY, String(this.minutes()));
    } catch {
      // The storage can be unavailable; the choice then lasts until the app closes.
    }
  }
}
