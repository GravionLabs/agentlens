import { PageHeader } from "../../ui/page-header";
import { Term } from "../../ui/term";
import { Budgets } from "./budgets";
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  signal,
} from "@angular/core";
import { answerOf, analysis, messageOf, trendAnalysis } from "../../core/analysis";
import { trendNote } from "../../core/delta";
import { FiltersService } from "../../core/filters.service";
import { WithoutService } from "../../core/without.service";
import { bound, exactTokens, number, pathLabel, tokens, usd } from "../../core/format";
import type { CostData, CostRow, SessionCost, WhatIfRow, WithoutReport } from "../../core/types";
import { trendStat } from "../../ui/stat-cards";
import { nullsLast } from "../../ui/sort";
import { Status } from "../../ui/status";
import { TrendCards } from "../../ui/trend-cards";
import { type BarRow, StackedBars } from "../../ui/stacked-bars";
import {
  HxButton,
  HxCell,
  HxChip,
  HxDataTable,
  HxField,
  HxForm,
  HxInput,
  HxSelect,
  type HxColumn,
} from "@gravionlabs/helix-ui";

/** A cost row prepared for the helix table: sortable raw values next to the display text. */
export interface CostView {
  key: string;
  label: string;
  requests: number;
  input: number;
  output: number;
  /** Only by day, where `input` is the uncached input alone. */
  cacheRead?: number;
  cacheWrite?: number;
  cost: number;
  costText: string;
  /** Only computed prices: shown with the estimate colour (the tilde is in `costText`). */
  estimated: boolean;
  premium: number;
  credits: number;
  /** Not grouped by model: raw counts to sort by (`null` is n/a) and the text with a tilde. */
  commits?: number | null;
  commitsText?: string;
  pullRequests?: number | null;
  pullRequestsText?: string;
  /** Cost per result to sort by (`null` is n/a) and the text; `~` when the result is an estimate. */
  perCommit?: number | null;
  perCommitText?: string;
  perPullRequest?: number | null;
  perPullRequestText?: string;
  /** The cost per result is an estimate: shown with the estimate colour. */
  outcomeEstimated?: boolean;
  /** Only a session: `false` marks one whose session-level figures are not of the period. */
  endedInPeriod?: boolean;
}

/** The cost per result: `n/a` without a value, `~$2.00` when a part is estimated. */
export function perResultText(v: number | null | undefined, estimated: boolean): string {
  return usd(v ?? null, estimated);
}

/** `n/a` for a source that records no results, `~2` when read from tool calls (at least that many). */
export function outcomeText(count: number | null, measured: boolean): string {
  return bound(count, measured);
}

/**
 * A session row of the cost report in the shape of the table. What the session delivered is n/a when
 * it does not end in the period.
 */
export function sessionView(s: SessionCost): CostView {
  const base = costView({
    key: s.session,
    requests: s.requests,
    input: s.input,
    output: s.output,
    cache_read: s.cache_read,
    cache_write: s.cache_write,
    measured_usd: s.measured_usd,
    estimated_usd: s.estimated_usd,
    unpriced_requests: s.unpriced_requests,
    premium_requests: 0,
    ai_credits: s.ai_credits,
    priced_as: s.priced_as,
  });
  const estimated = s.outcome_cost_estimated === true || !s.outcome_measured;
  const whole = (v: number | null | undefined) => (s.ended_in_period ? (v ?? null) : null);
  const commits = whole(s.commits);
  const pullRequests = whole(s.pull_requests);
  const perCommit = whole(s.usd_per_commit);
  const perPullRequest = whole(s.usd_per_pull_request);
  return {
    ...base,
    commits,
    commitsText: outcomeText(commits, s.outcome_measured),
    pullRequests,
    pullRequestsText: outcomeText(pullRequests, s.outcome_measured),
    perCommit,
    perCommitText: perResultText(perCommit, estimated),
    perPullRequest,
    perPullRequestText: perResultText(perPullRequest, estimated),
    outcomeEstimated: estimated,
    endedInPeriod: s.ended_in_period,
  };
}

/** A row of a grouping by project, branch or issue with its outcome columns. */
export function outcomeView(r: CostRow): CostView {
  const measured = r.outcome_measured === true;
  const estimated = r.outcome_cost_estimated === true || !measured;
  return {
    ...costView(r),
    commits: r.commits ?? null,
    commitsText: outcomeText(r.commits ?? null, measured),
    pullRequests: r.pull_requests ?? null,
    pullRequestsText: outcomeText(r.pull_requests ?? null, measured),
    perCommit: r.usd_per_commit ?? null,
    perCommitText: perResultText(r.usd_per_commit, estimated),
    perPullRequest: r.usd_per_pull_request ?? null,
    perPullRequestText: perResultText(r.usd_per_pull_request, estimated),
    outcomeEstimated: estimated,
  };
}

export function costView(r: CostRow): CostView {
  return {
    key: r.key,
    label: pathLabel(r.key),
    requests: r.requests,
    input: r.input + r.cache_read + r.cache_write,
    output: r.output,
    cost: r.measured_usd + r.estimated_usd,
    costText: money(r),
    estimated: r.estimated_usd > 0 && r.measured_usd === 0,
    premium: r.premium_requests,
    credits: r.ai_credits,
  };
}

/** A day row with every token class in its own column. */
export function dayView(r: CostRow): CostView {
  return { ...costView(r), input: r.input, cacheRead: r.cache_read, cacheWrite: r.cache_write };
}

/** The bar of one day: its measured (solid) and estimated (hatched) cost, the total as text. */
export function dayBar(r: CostRow): BarRow {
  const color = "var(--c-load)";
  return {
    label: r.key,
    total: amount(r),
    segments: [
      { label: "measured", value: r.measured_usd, color, estimated: false },
      { label: "estimated", value: r.estimated_usd, color, estimated: true },
    ],
  };
}

/**
 * A what-if row with the difference computed, so the table can sort it. A row whose requests are
 * all excluded has no prices (`null`, n/a), not a price of zero.
 */
export interface WhatIfView extends Omit<WhatIfRow, "actual_usd" | "what_if_usd"> {
  actual_usd: number | null;
  what_if_usd: number | null;
  diff: number | null;
}

export function whatIfView(r: WhatIfRow): WhatIfView {
  if (r.requests === 0) return { ...r, actual_usd: null, what_if_usd: null, diff: null };
  return { ...r, diff: r.what_if_usd - r.actual_usd };
}

/** A row of the without table; the total row has an empty kind. */
export interface WithoutView {
  item: string;
  kind: string;
  installations: number | null;
  requests: number;
  tokens: number;
  cost: number;
  /** `n/a` when no request of the row has a price. */
  costText: string;
}

/** The rows of a without report followed by its total, with the cost as text (`n/a` unpriced). */
export function withoutViews(w: WithoutReport): WithoutView[] {
  const text = (usdValue: number, requests: number, unpriced: number) =>
    requests > 0 && unpriced >= requests ? "n/a" : usd(usdValue, true);
  return [
    ...w.rows.map((r) => ({
      item: r.item,
      kind: r.kind,
      installations: r.installations,
      requests: r.requests,
      tokens: r.tokens.count,
      cost: r.cost_usd,
      costText: text(r.cost_usd, r.requests, r.unpriced_requests),
    })),
    {
      item: "Total",
      kind: "",
      installations: null,
      requests: w.total.requests,
      tokens: w.total.tokens.count,
      cost: w.total.cost_usd,
      costText: text(w.total.cost_usd, w.total.requests, w.total.unpriced_requests),
    },
  ];
}

/** `+$1.20` or `-$0.40`, with a tilde for an estimate (`-~$0.40`); `n/a` without a value. */
export function signedUsd(d: number | null, estimated = false): string {
  if (d === null) return usd(d);
  return `${d < 0 ? "-" : "+"}${usd(Math.abs(d), estimated)}`;
}

export type By = "model" | "project" | "branch" | "issue" | "session" | "day";

const GROUPS: { id: By; label: string }[] = [
  { id: "model", label: "Model" },
  { id: "project", label: "Project" },
  { id: "branch", label: "Branch" },
  { id: "issue", label: "Issue" },
  { id: "session", label: "Session" },
  { id: "day", label: "Day" },
];

/** How the core starts the error of a what-if model it cannot price. */
const WHAT_IF_ERROR = "no price for the what-if model";

/** AI credits with two decimals; nothing when the client recorded none (never `0.00`). */
export function credits(v: number): string {
  return v > 0 ? v.toFixed(2) : "";
}

/** ` (priced as <key>)` where a price of another version was used, else nothing. */
export function pricedAsMark(pricedAs: Record<string, string> | undefined): string {
  const keys = [...new Set(Object.values(pricedAs ?? {}))].sort();
  return keys.length > 0 ? ` (priced as ${keys.join(", ")})` : "";
}

/**
 * `$1.50`, `~$1.50` for computed values, `$1.50 + ~$2.00` for a mix, `unpriced` without any price,
 * marked where a price of another version was used.
 */
export function money(r: CostRow): string {
  return amount(r) + pricedAsMark(r.priced_as);
}

function amount(r: CostRow): string {
  const measured = r.measured_usd > 0;
  const estimated = r.estimated_usd > 0;
  if (measured && estimated) return `${usd(r.measured_usd)} + ${usd(r.estimated_usd, true)}`;
  if (estimated) return usd(r.estimated_usd, true);
  if (measured) return usd(r.measured_usd);
  return r.requests > 0 && r.unpriced_requests === r.requests ? "unpriced" : usd(0);
}

@Component({
  selector: "app-cost",
  imports: [
    PageHeader,
    Term,
    Budgets,
    Status,
    TrendCards,
    StackedBars,
    HxButton,
    HxCell,
    HxChip,
    HxDataTable,
    HxField,
    HxForm,
    HxInput,
    HxSelect,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./cost.html",
  styles: `
    h3 {
      margin: 20px 0 6px;
      font-size: var(--h-font-size-md);
    }
    .controls {
      display: flex;
      flex-direction: column;
      gap: var(--h-space-4);
      max-width: 28rem;
      margin: var(--h-space-3) 0;
      --h-inputtext-border-color: transparent;
      --h-select-border-color: transparent;
    }
    .actions {
      display: flex;
      gap: var(--h-space-2);
    }
    .chips {
      display: flex;
      flex-wrap: wrap;
      gap: var(--h-space-2);
      list-style: none;
      margin: var(--h-space-2) 0;
      padding: 0;
    }
    .warning {
      color: var(--h-tag-warn-color);
    }
    .total {
      margin: 10px 0;
    }
    .est {
      color: var(--h-tag-warn-color);
    }
  `,
})
export class Cost {
  protected readonly by = signal<By>("model");
  protected readonly whatIf = signal("");
  protected readonly draft = signal("");
  /** Why the entry was not applied; shown below its field. */
  protected readonly entryError = signal<string | null>(null);
  protected readonly groups = GROUPS;
  protected readonly without = inject(WithoutService);
  protected readonly money = money;
  protected readonly n = number;
  protected readonly tokens = tokens;
  protected readonly tip = exactTokens;

  protected readonly res = analysis<CostData>("cost", () => ({
    by: this.by(),
    whatIf: this.whatIf() || null,
    without: this.without.items(),
  }));

  protected readonly answer = computed(() => answerOf(this.res));

  constructor() {
    // A model the core cannot price is an error of the entry: it moves to the field, and the view
    // loads again without the what-if.
    effect(() => {
      const error = this.res.error();
      if (!error) return;
      const message = messageOf(error);
      if (!message.startsWith(WHAT_IF_ERROR)) return;
      this.entryError.set(message);
      this.whatIf.set("");
    });
  }

  protected readonly compare = inject(FiltersService).compare;
  protected readonly trend = trendAnalysis();
  protected readonly note = computed(() => {
    const w = answerOf(this.trend)?.data.windows;
    return w ? trendNote(w) : "";
  });
  protected readonly trendStats = computed(() => {
    const t = answerOf(this.trend)?.data;
    if (!t) return [];
    const perDay = t.windows.normalized;
    return [
      trendStat("Measured cost", t.cost.measured_usd, "usd", { good: "down", perDay }),
      trendStat("Estimated cost", t.cost.estimated_usd, "usd", { good: "down", perDay }),
      trendStat("Unpriced requests", t.cost.unpriced_requests, "count", { good: "down", perDay }),
    ];
  });

  protected readonly rows = computed(() => this.answer()?.data.report.rows ?? []);
  /** No total without rows: the empty table already says that there is no usage. */
  protected readonly total = computed(() =>
    this.rows().length > 0 ? (this.answer()?.data.report.total ?? null) : null,
  );
  /**
   * What the empty row of the table says: while loading and after a failure it does not claim that
   * there is no usage.
   */
  protected readonly emptyMessage = computed(() => {
    if (this.res.isLoading()) return "Loading cost…";
    if (this.res.error()) return "Cost could not be loaded. Use Try again to load it.";
    return "No usage found. Choose a longer period or other filters.";
  });
  protected readonly unpriced = computed(() =>
    Object.entries(this.answer()?.data.report.unpriced_models ?? {}).map(([m, n]) => `${m} (${n})`),
  );
  protected readonly pricedAs = computed(() =>
    Object.entries(this.answer()?.data.report.priced_as_models ?? {}).map(
      ([m, p]) =>
        `${m} as ${p.priced_as} (${p.requests} ${p.requests === 1 ? "request" : "requests"})`,
    ),
  );
  /** The model column carries the mark of the actual cost. */
  protected readonly whatIfRows = computed(() => {
    const data = this.answer()?.data;
    const w = data?.what_if;
    if (!w) return [];
    const models = data.report.priced_as_models ?? {};
    return [
      ...w.rows.map((r) => {
        const key = models[r.model]?.priced_as;
        return { ...r, model: r.model + pricedAsMark(key ? { [r.model]: key } : {}) };
      }),
      { ...w.total, model: "Total" + pricedAsMark(data.report.total.priced_as) },
    ].map(whatIfView);
  });

  protected readonly withoutRows = computed(() => {
    const w = this.answer()?.data.without;
    return w ? withoutViews(w) : [];
  });

  protected readonly views = computed(() => {
    const report = this.answer()?.data.report;
    if (this.by() === "session" && report?.sessions) return report.sessions.map(sessionView);
    const view = { model: costView, day: dayView }[this.by() as "model" | "day"] ?? outcomeView;
    return this.rows().map((r) => view(r));
  });

  /** The bars of the grouping by day, in the order of the report: oldest day first. */
  protected readonly dayBars = computed(() => (this.by() === "day" ? this.rows().map(dayBar) : []));

  /** Commits and pull requests belong to sessions: neither a model nor a day has them. */
  protected readonly hasOutcomes = computed(() => this.by() !== "model" && this.by() !== "day");

  /** The counts leave out sessions of sources without commit data (a mixed row). */
  protected readonly partialOutcome = computed(
    () =>
      this.hasOutcomes() &&
      this.by() !== "session" &&
      (this.rows().some((r) => r.outcome_partial) ||
        this.answer()?.data.report.total.outcome_partial === true),
  );

  protected readonly hasUnended = computed(() =>
    this.views().some((v) => v.endedInPeriod === false),
  );

  protected readonly columns = computed<HxColumn[]>(() => [
    {
      field: "key",
      header: GROUPS.find((g) => g.id === this.by())?.label ?? "Group",
      sortable: true,
    },
    { field: "requests", header: "Requests", align: "right", sortable: true },
    { field: "input", header: "Input", align: "right", sortable: true },
    ...(this.by() === "day"
      ? [
          { field: "cacheRead", header: "Cache read", align: "right" as const, sortable: true },
          { field: "cacheWrite", header: "Cache write", align: "right" as const, sortable: true },
        ]
      : []),
    { field: "output", header: "Output", align: "right", sortable: true },
    { field: "cost", header: "Cost", align: "right", sortable: true },
    ...(this.rows().some((r) => r.premium_requests > 0)
      ? [{ field: "premium", header: "Premium requests", align: "right" as const, sortable: true }]
      : []),
    ...(this.rows().some((r) => r.ai_credits > 0)
      ? [{ field: "credits", header: "AI credits", align: "right" as const, sortable: true }]
      : []),
    ...(this.hasOutcomes()
      ? [
          { field: "commits", header: "Commits", align: "right" as const, sortable: true },
          {
            field: "pullRequests",
            header: "Pull requests",
            align: "right" as const,
            sortable: true,
          },
          { field: "perCommit", header: "Per commit", align: "right" as const, sortable: true },
          {
            field: "perPullRequest",
            header: "Per pull request",
            align: "right" as const,
            sortable: true,
          },
        ]
      : []),
  ]);

  /** `3 commits (~$2.00 each), 1 pull request (~$6.00 each)` for the total of a grouping. */
  protected outcomeTotal(t: CostRow): string {
    const v = outcomeView(t);
    return `${v.commitsText} commits (${v.perCommitText} each), ${v.pullRequestsText} pull requests (${v.perPullRequestText} each)`;
  }

  protected readonly usd = usd;
  protected readonly barValue = (v: number) => usd(v);
  protected readonly credits = credits;
  protected readonly signedUsd = signedUsd;
  protected readonly sort = nullsLast;

  protected readonly withoutColumns: HxColumn[] = [
    { field: "item", header: "Item" },
    { field: "kind", header: "Kind" },
    { field: "installations", header: "Installations", align: "right" },
    { field: "requests", header: "Requests", align: "right" },
    { field: "tokens", header: "Tokens", align: "right" },
    { field: "cost", header: "Cost", align: "right" },
  ];

  protected readonly whatIfColumns: HxColumn[] = [
    { field: "model", header: "Model", sortable: true },
    { field: "requests", header: "Requests", align: "right", sortable: true },
    { field: "actual_usd", header: "Actual", align: "right", sortable: true },
    { field: "what_if_usd", header: "What-if", align: "right", sortable: true },
    { field: "diff", header: "Difference", align: "right", sortable: true },
    { field: "excluded_requests", header: "Excluded", align: "right", sortable: true },
  ];

  protected apply(event: Event): void {
    event.preventDefault();
    const entry = this.draft().trim();
    if (!entry) {
      this.entryError.set("Enter a model id prefix.");
      return;
    }
    this.entryError.set(null);
    this.whatIf.set(entry);
  }

  protected edit(event: Event): void {
    this.draft.set((event.target as HTMLInputElement).value);
    this.entryError.set(null);
  }

  protected clearWhatIf(): void {
    this.draft.set("");
    this.entryError.set(null);
    this.whatIf.set("");
  }
}
