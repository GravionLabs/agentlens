import { ChangeDetectionStrategy, Component, computed, effect, inject } from "@angular/core";
import { HxField, HxSelect, HxTree, HxTreeNodeTemplate } from "@gravionlabs/helix-ui";
import { analysis, answerOf } from "../../core/analysis";
import { day, number, sourceLabel } from "../../core/format";
import type { CallTree, SessionSummary } from "../../core/types";
import { Status } from "../../ui/status";
import { CallTreeSession } from "./call-tree-session";
import { countNodes, hasRuns, hasUnknownCaller, treeNodes } from "./call-tree-nodes";

/** The call tree of one session, with its picker. Loads only while it exists. */
@Component({
  selector: "app-call-tree",
  imports: [Status, HxField, HxSelect, HxTree, HxTreeNodeTemplate],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./call-tree.html",
  styles: `
    :host {
      display: block;
    }
    .pick {
      width: fit-content;
      min-width: min(24rem, 100%);
      max-width: 100%;
      margin: var(--h-space-2) 0;
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: baseline;
      column-gap: var(--h-space-3);
    }
    .kind,
    .figure {
      color: var(--h-text-muted-color);
      font-size: var(--h-font-size-sm);
    }
    .est {
      color: var(--h-tag-warn-color);
    }
  `,
})
export class CallTreeView {
  private readonly session = inject(CallTreeSession);

  protected readonly list = analysis<SessionSummary[]>("sessions");
  protected readonly listed = computed(() => answerOf(this.list));
  protected readonly sessions = computed(() => answerOf(this.list)?.data ?? []);

  /** The chosen session, or the newest one. */
  protected readonly current = computed(() => {
    const all = this.sessions();
    const p = this.session.picked();
    if (p && all.some((s) => this.key(s) === p)) return p;
    return all.length > 0 ? this.key(all[0]) : null;
  });

  private readonly selected = computed(() => {
    const current = this.current();
    if (current === null) return null;
    const [source, ...id] = current.split("|");
    return { source, id: id.join("|") };
  });

  protected readonly res = analysis<CallTree>(
    "call_tree",
    () => ({ ...this.selected() }),
    () => this.selected() !== null,
  );

  protected readonly tree = computed(() =>
    this.current() ? (answerOf(this.res)?.data ?? null) : null,
  );
  protected readonly nodes = computed(() => {
    const t = this.tree();
    return t ? treeNodes(t) : [];
  });
  protected readonly noRuns = computed(() => {
    const t = this.tree();
    return t !== null && !hasRuns(t.root);
  });
  protected readonly unknownCaller = computed(() => {
    const t = this.tree();
    return t !== null && hasUnknownCaller(t.root);
  });
  protected readonly shownNodes = computed(() => {
    const t = this.tree();
    return t ? countNodes(t.root) : 0;
  });

  protected readonly n = number;

  constructor() {
    effect(() => this.session.shown.set(this.selected()));
  }

  protected key(s: SessionSummary): string {
    return `${s.source}|${s.id}`;
  }

  protected describe(s: SessionSummary): string {
    const where = s.project
      ? s.project.split("/").filter(Boolean).slice(-2).join("/")
      : "no project";
    return `${day(s.ended_at)} · ${sourceLabel(s.source)} · ${where} · ${number(s.requests)} requests`;
  }

  protected choose(value: unknown): void {
    // A cleared value is ignored: the view keeps the chosen session.
    if (typeof value === "string") this.session.picked.set(value);
  }
}
