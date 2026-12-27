import { Injectable, signal } from "@angular/core";

/** The session of the call tree, shared with the view around it: its tabs destroy their content. */
@Injectable()
export class CallTreeSession {
  /** The key the user chose, kept over a change of the tab; `null` until then. */
  readonly picked = signal<string | null>(null);
  /** Source and id of the session the tree shows, for the export; `null` without one. */
  readonly shown = signal<{ source: string; id: string } | null>(null);
}
