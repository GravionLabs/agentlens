import { Injectable, InjectionToken, Injector, computed, inject, signal } from "@angular/core";
import { FIXED_ZONE } from "./backend";
import { Ipc } from "./ipc";

const KEY = "agentlens.timezone";

/** A zone the build is pinned to (the demo and its screenshots), or null. */
export const FIXED_TIME_ZONE = new InjectionToken<string | null>("fixed time zone", {
  providedIn: "root",
  factory: () => FIXED_ZONE,
});

function read(): string {
  try {
    return localStorage.getItem(KEY) ?? "";
  } catch {
    return "";
  }
}

/** Whether this runtime can show times in `name`. */
function supported(name: string): boolean {
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: name });
    return true;
  } catch {
    return false;
  }
}

/** The stored choice; "" is the system's zone. */
const choice = signal(read());
/** The zones the backend accepts; null until it answers. */
const known = signal<string[] | null>(null);
const fixed = signal<string | null>(FIXED_ZONE);

/**
 * The zone of every time and day, as an IANA name; null is the system's. A stored zone that the
 * webview or the backend does not know is the system's. Readable by plain functions such as `day()`.
 */
export const activeZone = computed<string | null>(() => {
  const pinned = fixed();
  if (pinned) return pinned;
  const name = choice();
  if (!name || !supported(name)) return null;
  return (known()?.includes(name) ?? true) ? name : null;
});

/** The time zone setting, remembered between runs when the storage allows it. */
@Injectable({ providedIn: "root" })
export class TimeZoneService {
  private readonly injector = inject(Injector);
  readonly zone = activeZone;
  /** Whether the build pins the zone, so there is nothing to choose. */
  readonly pinned = inject(FIXED_TIME_ZONE) !== null;

  /** The zones to choose from, besides the system's. */
  readonly names = computed(() => {
    const current = this.zone();
    const names = (known() ?? []).filter(supported);
    return current && !names.includes(current) ? [current, ...names] : names;
  });

  constructor() {
    fixed.set(inject(FIXED_TIME_ZONE));
    choice.set(read());
    known.set(null);
  }

  /**
   * Asks the backend which zones it accepts, once at start. Without an answer every zone the webview
   * knows stays usable.
   */
  load(): void {
    void this.injector
      .get(Ipc)
      .invoke<string[]>("time_zones")
      .then((names) => known.set(names.length > 0 ? names : null))
      .catch(() => undefined);
  }

  /** Uses the zone `name`; "" is the system's. */
  set(name: string): void {
    choice.set(name);
    try {
      localStorage.setItem(KEY, name);
    } catch {
      // The storage can be unavailable; the choice then lasts until the app closes.
    }
  }
}
