import { PageHeader } from "../../ui/page-header";
import { ChangeDetectionStrategy, Component, computed, inject, signal } from "@angular/core";
import { answerOf, analysis } from "../../core/analysis";
import type { ExportFormat } from "../../core/export.service";
import {
  bound,
  exactTokens,
  number,
  percent,
  seconds,
  shortId,
  shortPath,
  sourceLabel,
  tokens,
  usd,
} from "../../core/format";
import type { CallEdge, FlowData, SessionGrowth, ToolErrors } from "../../core/types";
import { HelpLink, termTitle } from "../../ui/help-link";
import { nullsLast } from "../../ui/sort";
import { Status } from "../../ui/status";
import { Term } from "../../ui/term";
import { CallTreeView } from "./call-tree";
import { CallTreeSession } from "./call-tree-session";
import {
  HxCell,
  HxColumnHeader,
  HxDataTable,
  HxTab,
  HxTabContent,
  HxTabList,
  HxTabPanel,
  HxTabPanels,
  HxTabs,
  type HxColumn,
} from "@gravionlabs/helix-ui";

type Tab = "growth" | "errors" | "hooks" | "calls" | "tree";

const TABS: { id: Tab; label: string }[] = [
  { id: "growth", label: "Context growth" },
  { id: "errors", label: "Tool errors" },
  { id: "hooks", label: "Hooks and permissions" },
  { id: "calls", label: "Calls" },
  { id: "tree", label: "Call tree" },
];

const FLOW_FORMATS: ExportFormat[] = ["json", "csv"];
const TREE_FORMATS: ExportFormat[] = ["json"];

/** An error row with its sortable rate next to it. */
export interface ErrorView extends ToolErrors {
  rate: number | null;
}

export function errorView(t: ToolErrors): ErrorView {
  return { ...t, rate: errorRate(t) };
}

/** What only a whole session has: `null` (n/a) when the session does not end in the period. */
type WholeSession = "first_tokens" | "last_tokens" | "peak_tokens" | "near_limit";

/** A growth row with the number of compactions as a sortable value. */
export interface GrowthView extends Omit<SessionGrowth, WholeSession> {
  first_tokens: number | null;
  last_tokens: number | null;
  peak_tokens: number | null;
  near_limit: boolean | null;
  compactionCount: number;
}

export function growthView(g: SessionGrowth): GrowthView {
  const view = { ...g, compactionCount: g.compactions.length };
  if (g.ended_in_period) return view;
  return {
    ...view,
    first_tokens: null,
    last_tokens: null,
    peak_tokens: null,
    near_limit: null,
    files_written: null,
    files_read: null,
  };
}

/** A relation of the call graph with its token total and its cost as sortable values. */
export interface CallView extends CallEdge {
  total_tokens: number;
  /** `null` without any price: n/a, as on the command line. */
  cost: number | null;
  estimated: boolean;
}

export function callView(e: CallEdge): CallView {
  const cost = e.usd_measured + e.usd_estimated;
  return {
    ...e,
    total_tokens: e.input + e.cache_read + e.cache_write + e.output,
    cost: e.unpriced_requests > 0 && cost === 0 ? null : cost,
    estimated: e.usd_estimated > 0,
  };
}

export function errorRate(t: ToolErrors): number | null {
  return t.calls === 0 ? null : t.errors / t.calls;
}

@Component({
  selector: "app-flow",
  imports: [
    PageHeader,
    Status,
    HxDataTable,
    HxCell,
    HxColumnHeader,
    HxTabs,
    HxTabList,
    HxTab,
    HxTabPanels,
    HxTabPanel,
    HxTabContent,
    HelpLink,
    Term,
    CallTreeView,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
  providers: [CallTreeSession],
  templateUrl: "./flow.html",
  styles: `
    .est {
      color: var(--h-tag-warn-color);
    }
    h3 {
      margin: 20px 0 6px;
      font-size: var(--h-font-size-md);
    }
    hx-tabs {
      display: block;
      margin-top: var(--h-space-3);
      /* The panels sit in the page, not in a card: no side padding. */
      --h-tabs-tabpanel-padding: var(--h-space-3) 0 0;
      /* The tab scroller clips what hangs below the tabs: keep the active bar inside. */
      --h-tabs-tab-margin: 0;
      --h-tabs-active-bar-bottom: 0;
      --h-tabs-tab-border-color: transparent;
    }
  `,
})
export class Flow {
  protected readonly res = analysis<FlowData>("flow");
  protected readonly answer = computed(() => answerOf(this.res));
  protected readonly tab = signal<Tab>("growth");
  protected readonly tabs = TABS;
  private readonly treeSession = inject(CallTreeSession);

  /** The tree exports the shown session as JSON; the other tabs their table as JSON or CSV. */
  protected readonly exported = computed(() => {
    if (this.tab() !== "tree") {
      return { view: "flow", formats: FLOW_FORMATS, options: { section: this.tab() } };
    }
    const shown = this.treeSession.shown();
    return {
      // Without a session there is nothing to export: no menu.
      view: shown ? "call-tree" : undefined,
      formats: TREE_FORMATS,
      options: shown ? { source: shown.source, session: shown.id } : undefined,
    };
  });

  /** `hx-tabs` reports a plain string; only one of the offered tabs sets the signal. */
  protected selectTab(value: string | null): void {
    const chosen = TABS.find((t) => t.id === value);
    if (chosen) this.tab.set(chosen.id);
  }

  protected readonly sort = nullsLast;
  protected readonly source = sourceLabel;
  protected readonly shortId = shortId;
  protected readonly shortPath = shortPath;
  protected readonly n = number;
  protected readonly percent = percent;
  protected readonly seconds = seconds;
  protected readonly tokens = tokens;
  protected readonly tip = exactTokens;
  protected readonly files = bound;
  protected readonly usd = usd;

  protected readonly growth = computed(() =>
    (answerOf(this.res)?.data.growth.sessions ?? []).map(growthView),
  );
  protected readonly errors = computed(() =>
    (answerOf(this.res)?.data.errors.tools ?? []).map(errorView),
  );
  protected readonly loops = computed(() => answerOf(this.res)?.data.errors.loops ?? []);
  protected readonly hooks = computed(() => answerOf(this.res)?.data.hooks.hooks ?? []);
  protected readonly permissions = computed(() => answerOf(this.res)?.data.hooks.permissions ?? []);
  /** In the order of the answer (by cost, then runs), which is the order of the command line. */
  protected readonly calls = computed(() =>
    (answerOf(this.res)?.data.calls.edges ?? []).map(callView),
  );
  protected readonly unavailable = computed(() =>
    Object.entries(answerOf(this.res)?.data.hooks.unavailable ?? {}).map(
      ([s, n]) =>
        `${sourceLabel(s)}: not available, the client records neither hooks nor permission prompts (${n} sessions).`,
    ),
  );

  protected compactionTip(g: GrowthView): string | null {
    return g.compactions.length > 0
      ? `Size before each compaction: ${g.compactions.map(number).join(", ")}`
      : null;
  }

  protected readonly growthColumns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "session", header: "Session", sortable: true },
    { field: "project", header: "Project", sortable: true },
    { field: "model", header: "Model", sortable: true },
    { field: "requests", header: "Requests", align: "right", sortable: true },
    { field: "first_tokens", header: "First", align: "right", sortable: true },
    { field: "last_tokens", header: "Last", align: "right", sortable: true },
    {
      field: "peak_tokens",
      header: "Peak",
      title: termTitle("peak"),
      align: "right",
      sortable: true,
    },
    {
      field: "compactionCount",
      header: "Compactions",
      title: termTitle("compaction"),
      align: "right",
      sortable: true,
    },
    {
      field: "near_limit",
      header: "Near limit",
      title: "At least 90% of the model's window",
      sortable: true,
    },
    {
      field: "files_written",
      header: "Files written",
      title: termTitle("files-touched"),
      align: "right",
      sortable: true,
    },
    {
      field: "files_read",
      header: "Files read",
      title: termTitle("files-touched"),
      align: "right",
      sortable: true,
    },
  ];

  protected readonly errorColumns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "tool", header: "Tool", sortable: true },
    { field: "calls", header: "Calls", align: "right", sortable: true },
    { field: "errors", header: "Errors", align: "right", sortable: true },
    { field: "rate", header: "Error rate", align: "right", sortable: true },
    { field: "unknown", header: "Unknown", align: "right", sortable: true },
    { field: "loops", header: "Retry loops", align: "right", sortable: true },
  ];

  protected readonly loopColumns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "session", header: "Session", sortable: true },
    { field: "tool", header: "Tool", sortable: true },
    { field: "input", header: "Input", sortable: true },
    { field: "calls", header: "Calls", align: "right", sortable: true },
    { field: "errors", header: "Errors", align: "right", sortable: true },
  ];

  protected readonly callColumns: HxColumn[] = [
    { field: "from", header: "From", sortable: true },
    { field: "to", header: "To", sortable: true },
    { field: "runs", header: "Runs", align: "right", sortable: true },
    { field: "sessions", header: "Sessions", align: "right", sortable: true },
    { field: "requests", header: "Requests", align: "right", sortable: true },
    { field: "total_tokens", header: "Tokens", align: "right", sortable: true },
    { field: "cost", header: "Cost", align: "right", sortable: true },
  ];

  protected readonly hookColumns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "hook", header: "Hook", sortable: true },
    { field: "runs", header: "Runs", align: "right", sortable: true },
    { field: "failures", header: "Failures", align: "right", sortable: true },
    { field: "unknown", header: "No outcome", align: "right", sortable: true },
    { field: "total_ms", header: "Runtime (s)", align: "right", sortable: true },
  ];

  protected readonly permissionColumns: HxColumn[] = [
    { field: "source", header: "Source", sortable: true },
    { field: "prompts", header: "Prompts", align: "right", sortable: true },
    { field: "answered", header: "Answered", align: "right", sortable: true },
    {
      field: "total_wait_ms",
      header: "Wait (s)",
      title: termTitle("permission-wait"),
      align: "right",
      sortable: true,
    },
  ];
}
