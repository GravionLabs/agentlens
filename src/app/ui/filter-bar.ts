import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  resource,
  signal,
} from "@angular/core";
import {
  HxDateTimeRangePicker,
  type HxDateTimeRangePreset,
  type HxDateTimeRangeValue,
  HxInput,
  HxInputNumber,
  HxMultiSelect,
  HxSelect,
  HxSwitch,
} from "@gravionlabs/helix-ui";
import { CUSTOM, FiltersService, LAST_UNITS, PERIODS } from "../core/filters.service";
import { fromPicker, toPicker } from "../core/format";
import { Ipc } from "../core/ipc";
import { SOURCES, type Answer, type EfficiencyReport, type SourceId } from "../core/types";

@Component({
  selector: "app-filter-bar",
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [HxSelect, HxMultiSelect, HxInput, HxInputNumber, HxDateTimeRangePicker, HxSwitch],
  templateUrl: "./filter-bar.html",
  styles: `
    /* In the toolbar of the shell: it takes the free width there. */
    :host {
      display: block;
      flex: 1 1 auto;
      min-width: 0;
      container-type: inline-size;
    }
    /* The toolbar is one row: the bar shrinks, never wraps. */
    .bar {
      display: flex;
      flex-wrap: nowrap;
      align-items: center;
      gap: var(--h-space-2, 8px);
      /* Where the fields do not fit side by side, the row scrolls inside the toolbar. */
      overflow-x: auto;
      padding: 3px;
      scrollbar-width: thin;
    }
    .field {
      flex: 1 1 10rem;
      min-width: 9rem;
      max-width: 16rem;
    }
    /* Wide enough for the whole placeholder and a typical path (1280 px and up). */
    .field.project {
      flex: 2 1 16rem;
      min-width: 16rem;
      max-width: 28rem;
    }
    /* The number and the unit stay readable when the row scrolls. */
    .field.last {
      min-width: 11rem;
    }
    /*
     * The toolbar is one row, so the bar cannot wrap. Where the fields no longer fit side by
     * side (the custom period adds two more), they give up their minimum widths and shrink
     * together, and the switch drops its text: nothing is clipped or overlaps. The container is
     * the bar itself, not the window (it shares the toolbar with the
     * refresh button), so the directory field keeps its 16rem minimum here: its placeholder
     * stays whole at a 1280 px window and the other fields shrink around it.
     */
    @container (max-width: 70rem) {
      .field:not(.project),
      .field.last,
      .range {
        flex: 1 1 0;
        min-width: 0;
      }
      .compare-text {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
      }
    }
    .pair {
      display: grid;
      grid-template-columns: 4.5rem 1fr;
      gap: 6px;
    }
    .range {
      min-width: 14rem;
      max-width: 24rem;
    }
    /* Below the toolbar, so it never changes the toolbar height. */
    .error {
      position: fixed;
      top: calc(3rem + 12px);
      right: 1rem;
      z-index: 998;
      margin: 0;
      padding: 4px 8px;
      background: var(--h-surface-overlay);
      border: 1px solid var(--h-border-panel);
      border-radius: 4px;
      color: var(--h-tag-danger-color);
      font-size: var(--h-font-size-sm);
    }
    .compare {
      display: inline-flex;
      flex: 0 0 auto;
      align-items: center;
      gap: 6px;
      font-size: var(--h-font-size-sm);
      white-space: nowrap;
    }
    /* The fields keep their labels for assistive technology; the toolbar has no room to show them. */
    label:not(.compare) {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  `,
})
export class FilterBar {
  protected readonly filters = inject(FiltersService);
  protected readonly periodOptions = [...PERIODS, { value: CUSTOM, label: "Custom…" }];
  protected readonly custom = CUSTOM;
  protected readonly units = LAST_UNITS;
  protected readonly rangePresets: HxDateTimeRangePreset[] = PERIODS.filter((p) => p.value).map(
    (p) => {
      const n = Number.parseInt(p.value, 10);
      const ms = n * (p.value.endsWith("h") ? 3_600_000 : 86_400_000);
      return {
        label: p.label,
        from: () => toPicker(new Date(Date.now() - ms)),
        to: () => toPicker(new Date()),
      };
    },
  );

  /** Whether the custom inputs are open; they open with the "Custom…" choice or a custom window. */
  protected readonly customOpen = signal(this.filters.periodChoice() === CUSTOM);
  /** The inputs being edited; the filter only changes when they are valid. */
  private readonly draftLast = signal<number>(this.filters.last()?.last ?? 1);
  protected readonly lastUnit = signal<string>(this.filters.last()?.unit ?? "d");
  protected readonly lastError = signal<string | null>(null);
  protected readonly rangeError = signal<string | null>(null);
  /** An empty field is `null`; the draft keeps it as `NaN`, which the filters reject. */
  protected readonly lastValue = computed(() =>
    Number.isNaN(this.draftLast()) ? null : this.draftLast(),
  );
  /** Typed since the last apply. */
  private lastEdited = false;
  protected readonly rangeValue = computed<HxDateTimeRangeValue>(() => {
    const r = this.filters.range();
    return r
      ? { from: toPicker(new Date(r.from)), to: toPicker(new Date(r.to)) }
      : { from: null, to: null };
  });
  protected readonly sources = SOURCES;
  private readonly ipc = inject(Ipc);

  // The roles of the period under the other filters, not under the role filter itself, so the
  // options stay when one is chosen.
  private readonly efficiency = resource({
    params: () => {
      return {
        filters: { ...this.filters.payload(), roles: [] as string[] },
        generation: this.filters.generation(),
      };
    },
    loader: ({ params }) =>
      this.ipc.invoke<Answer<EfficiencyReport>>("efficiency", { filters: params.filters }),
  });
  /** The row keys of the efficiency roles table; empty (and the select hidden) without runs. */
  protected readonly roles = computed(() => {
    const own = this.efficiency.hasValue() ? this.efficiency.value().data.roles : [];
    return [...new Set([...own.map((r) => r.role), ...this.filters.roles()])];
  });

  protected setSince(value: unknown): void {
    // A cleared or non-string value is ignored: the period keeps its last value.
    if (typeof value !== "string") return;
    if (value === CUSTOM) {
      this.customOpen.set(true);
      return;
    }
    this.customOpen.set(false);
    this.lastError.set(null);
    this.rangeError.set(null);
    this.filters.setSince(value);
  }

  /** The field reports every keystroke; only `commitLast` changes the filter. */
  protected editLast(value: number | null): void {
    this.draftLast.set(value ?? NaN);
    this.lastEdited = true;
  }

  /** On Enter and when the field is left, so typing `14` does not load `1` first. */
  protected commitLast(): void {
    if (!this.lastEdited) return;
    this.applyLast();
  }

  protected setLastUnit(unit: unknown): void {
    if (typeof unit !== "string") return;
    this.lastUnit.set(unit);
    this.applyLast();
  }

  private applyLast(): void {
    this.lastEdited = false;
    this.rangeError.set(null);
    this.lastError.set(this.filters.setLast(this.draftLast(), this.lastUnit()));
  }

  protected setRange(value: HxDateTimeRangeValue): void {
    this.lastError.set(null);
    // The picker reports an empty side while the user is still choosing; that is not an error yet.
    if (!value.from && !value.to) return;
    const from = value.from && fromPicker(value.from);
    const to = value.to && fromPicker(value.to);
    this.rangeError.set(this.filters.setRange(from, to));
  }

  protected setSources(ids: SourceId[]): void {
    const current = this.filters.sources();
    for (const id of new Set([...current, ...ids])) {
      if (current.includes(id) !== ids.includes(id)) this.filters.toggleSource(id);
    }
  }

  protected isChecked(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  protected setProject(event: Event): void {
    this.filters.setProject((event.target as HTMLInputElement).value);
  }
}
