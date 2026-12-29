import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from "@angular/core";
import { HxCell, HxDataTable, type HxColumn } from "@gravionlabs/helix-ui";
import { FiltersService } from "../../core/filters.service";
import {
  bound,
  dateTime,
  exactTokens,
  number,
  percent,
  shortPath,
  sourceLabel,
  timeOfDay,
  tokens,
  usd,
} from "../../core/format";
import { Ipc } from "../../core/ipc";
import { LiveService } from "../../core/live.service";
import { Poll } from "../../core/poll";
import type { Answer, LiveReport, LiveSession } from "../../core/types";
import { PageHeader } from "../../ui/page-header";
import { nullsLast } from "../../ui/sort";
import { Status } from "../../ui/status";

const DELAY_MS = 15_000;

/** A live session with the sortable raw values next to the display text. */
export interface LiveRow {
  source: string;
  project: string | null;
  worktree: string | null;
  branch: string | null;
  model: string | null;
  requests: number;
  cost: number | null;
  costText: string;
  costEstimated: boolean;
  context: number | null;
  share: number | null;
  subagents: number | null;
  subagentsText: string;
  subagentsEstimated: boolean;
  /** Milliseconds, so that it sorts by time. */
  lastAt: number;
  lastText: string;
}

export function liveRow(s: LiveSession): LiveRow {
  // Without a single priced request the cost is unknown, not zero.
  const known = s.requests > s.unpriced_requests;
  const cost = known ? s.measured_usd + s.estimated_usd : null;
  // As `agentlens status`: not all of it was reported by the client.
  const costEstimated = known && (s.estimated_usd > 0 || s.unpriced_requests > 0);
  const runs = s.running_subagents;
  return {
    source: sourceLabel(s.source),
    project: s.project,
    worktree: s.worktree,
    branch: s.branch,
    model: s.model,
    requests: s.requests,
    cost,
    costText: usd(cost, costEstimated),
    costEstimated,
    context: s.context_tokens,
    share: s.context_share,
    subagents: runs?.count ?? null,
    subagentsText: bound(runs?.count, runs?.measured ?? true),
    subagentsEstimated: runs !== null && !runs.measured,
    lastAt: Date.parse(s.last_event_at),
    lastText: s.last_event_at,
  };
}

/** The last answer of the backend and the window it was asked for. */
interface Shown {
  answer: Answer<LiveReport>;
  minutes: number;
}

@Component({
  selector: "app-live",
  imports: [PageHeader, Status, HxDataTable, HxCell],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./live.html",
  styles: `
    .note {
      color: var(--h-text-muted-color);
      font-size: var(--h-font-size-sm);
      margin: var(--h-space-2) 0;
    }
    hx-data-table {
      white-space: nowrap;
    }
    .cut {
      display: inline-block;
      max-width: 9rem;
      overflow: hidden;
      text-overflow: ellipsis;
      vertical-align: bottom;
    }
    .est {
      color: var(--h-tag-warn-color);
    }
  `,
})
export class Live {
  private readonly filters = inject(FiltersService);
  private readonly live = inject(LiveService);

  protected readonly shown = signal<Shown | null>(null);
  protected readonly error = signal<unknown>(undefined);
  protected readonly minutes = this.live.minutes;
  protected readonly rows = computed(() => (this.shown()?.answer.data.sessions ?? []).map(liveRow));
  protected readonly sort = nullsLast;
  protected readonly n = number;
  protected readonly tokens = tokens;
  protected readonly tip = exactTokens;
  protected readonly percent = percent;
  protected readonly shortPath = shortPath;
  protected readonly time = timeOfDay;
  protected readonly dateTime = dateTime;

  protected readonly columns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "project", header: "Project", sortable: true },
    { field: "branch", header: "Branch", sortable: true },
    { field: "model", header: "Model", sortable: true },
    { field: "requests", header: "Requests", align: "right", sortable: true },
    { field: "cost", header: "Cost", align: "right", sortable: true },
    { field: "context", header: "Context", align: "right", sortable: true },
    { field: "share", header: "Share", align: "right", sortable: true },
    { field: "subagents", header: "Subagents", align: "right", sortable: true },
    { field: "lastAt", header: "Last event", align: "right", sortable: true },
  ];

  private readonly poll: Poll<Shown>;

  constructor() {
    const ipc = inject(Ipc);
    // Not `analysis()`: an update must not drive the progress bar or disable Refresh.
    this.poll = new Poll<Shown>(
      {
        run: async () => {
          const minutes = this.live.minutes();
          const answer = await ipc.invoke<Answer<LiveReport>>("live", {
            filters: this.filters.payload(),
            minutes,
          });
          return { answer, minutes };
        },
        result: (shown) => {
          this.shown.set(shown);
          this.error.set(undefined);
        },
        failure: (error) => this.error.set(error),
      },
      DELAY_MS,
    );
    // The first run, and one more for each change of what the answer depends on, Refresh included.
    effect(() => {
      this.filters.sources();
      this.filters.project();
      this.filters.generation();
      this.live.minutes();
      untracked(() => this.poll.now());
    });
    inject(DestroyRef).onDestroy(() => this.poll.stop());
  }

  protected retry(): void {
    this.poll.now();
  }
}
