import { ChangeDetectionStrategy, Component, computed } from "@angular/core";
import { HxButton, HxMessage, HxProgressBar, HxTag } from "@gravionlabs/helix-ui";
import { answerOf, analysis, messageOf } from "../../core/analysis";
import { day, percent, usd } from "../../core/format";
import type { BudgetReport, BudgetUse } from "../../core/types";
import { Status } from "../../ui/status";
import { Term } from "../../ui/term";

/** A value of a budget entry as text; `estimated` gives it the estimate colour next to its tilde. */
export interface BudgetValue {
  text: string;
  estimated: boolean;
}

/** A budget of the report as its entry shows it. */
export interface BudgetView {
  name: string;
  /** `week from 2026-09-28 to 2026-10-04`: the first and the last day of the window. */
  window: string;
  /** The measured and the estimated part of the cost so far, or `n/a`. */
  cost: BudgetValue[];
  amount: string;
  share: BudgetValue;
  /** The length of the bar, 0 to 100; null for an unknown cost, which has no bar. */
  bar: number | null;
  projection: BudgetValue;
  tag: { text: "warning" | "exceeded"; severity: "warn" | "danger" } | null;
  /** Unpriced requests (not in the cost), premium requests and AI credits. */
  notes: string[];
}

function costParts(b: BudgetUse): BudgetValue[] {
  if (b.state === "unknown") return [{ text: usd(null), estimated: false }];
  const parts: BudgetValue[] = [];
  if (b.measured_usd > 0) parts.push({ text: usd(b.measured_usd), estimated: false });
  if (b.estimated_usd > 0) parts.push({ text: usd(b.estimated_usd, true), estimated: true });
  return parts.length > 0 ? parts : [{ text: usd(0), estimated: false }];
}

const requests = (n: number, kind: string) => `${n} ${kind} ${n === 1 ? "request" : "requests"}`;

function notes(b: BudgetUse): string[] {
  const list: string[] = [];
  if (b.unpriced_requests > 0) {
    const models = Object.entries(b.unpriced_models)
      .map(([model, n]) => `${model} (${n})`)
      .join(", ");
    const text = `${requests(b.unpriced_requests, "unpriced")}, not in the cost`;
    list.push(models ? `${text}: ${models}` : text);
  }
  if (b.premium_requests > 0) list.push(requests(b.premium_requests, "premium"));
  if (b.ai_credits > 0) list.push(`${b.ai_credits.toFixed(2)} AI credits`);
  return list;
}

export function budgetView(b: BudgetUse): BudgetView {
  // The window ends before `until`: its last day is the one of the instant before.
  const last = new Date(Date.parse(b.until) - 1).toISOString();
  const used = b.used_percent;
  const estimated = used !== null && b.estimated_usd > 0;
  return {
    name: b.name,
    window: `${b.per} from ${day(b.since)} to ${day(last)}`,
    cost: costParts(b),
    amount: usd(b.amount_usd),
    share: {
      text: used === null ? percent(null) : (estimated ? "~" : "") + percent(used / 100),
      estimated,
    },
    bar: used === null ? null : Math.min(used, 100),
    projection: {
      text: usd(b.projected_usd, true),
      estimated: b.projected_usd !== null,
    },
    tag:
      b.state === "exceeded"
        ? { text: "exceeded", severity: "danger" }
        : b.state === "warning"
          ? { text: "warning", severity: "warn" }
          : null,
    notes: notes(b),
  };
}

/**
 * The budgets of `budgets.json`, above the cost table. Without a budget it shows nothing at all, also
 * while it loads: most users have no budget file.
 */
@Component({
  selector: "app-budgets",
  imports: [HxButton, HxMessage, HxProgressBar, HxTag, Status, Term],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./budgets.html",
  styles: `
    h3 {
      margin: var(--h-space-4) 0 var(--h-space-2);
      font-size: var(--h-font-size-md);
    }
    ul {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
      gap: var(--h-space-3);
      list-style: none;
      margin: var(--h-space-2) 0;
      padding: 0;
    }
    li p {
      margin: var(--h-space-2) 0 0;
    }
    li p.name {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--h-space-2);
      margin: 0;
    }
    hx-progress-bar {
      display: block;
      margin-top: var(--h-space-2);
    }
    hx-message {
      display: block;
      margin: var(--h-space-2) 0;
    }
    .retry {
      margin-left: var(--h-space-2);
    }
    .est {
      color: var(--h-tag-warn-color);
    }
  `,
})
export class Budgets {
  protected readonly res = analysis<BudgetReport>("budget");
  private readonly answer = computed(() => answerOf(this.res));
  protected readonly budgets = computed(() => this.answer()?.data.budgets.map(budgetView) ?? []);
  protected readonly warnings = computed(() => this.answer()?.warnings ?? 0);
  protected readonly errors = computed(() => this.answer()?.errors ?? []);
  protected readonly failure = computed(() => {
    const error = this.res.error();
    return error ? messageOf(error) : null;
  });
}
