import { ChangeDetectionStrategy, Component, computed, signal } from "@angular/core";
import {
  HxCell,
  HxColumnHeader,
  HxDataTable,
  HxMessage,
  HxSelectButton,
  type HxColumn,
} from "@gravionlabs/helix-ui";
import { analysis, answerOf } from "../../core/analysis";
import { cpuTime, memory, number, shortId, shortPath } from "../../core/format";
import type { CommandRow, ResourceReport, ResourceRow } from "../../core/types";
import { HelpLink, termTitle } from "../../ui/help-link";
import { PageHeader } from "../../ui/page-header";
import { nullsLast } from "../../ui/sort";
import { Status } from "../../ui/status";
import { Term } from "../../ui/term";

type By = "session" | "project" | "branch" | "issue";

const GROUPINGS: { id: By; label: string }[] = [
  { id: "session", label: "Session" },
  { id: "project", label: "Project" },
  { id: "branch", label: "Branch" },
  { id: "issue", label: "Issue" },
];

/** The key of a row as shown: session ids are shortened, projects keep their last segments. */
export function keyLabel(by: By, key: string): string {
  if (by === "session") return shortId(key);
  return by === "project" ? shortPath(key) : key;
}

const PEAK_KINDS = { pss: "PSS", rss: "RSS", mixed: "mixed" } as const;

/** The values both tables show, flat so the table can sort them (`null`: no samples, n/a). */
function values(row: ResourceRow | CommandRow) {
  const peak = row.peak_memory;
  const cpu = row.cpu_time;
  return {
    peakBytes: peak?.bytes ?? null,
    peakText: peak ? memory(peak.bytes, !peak.measured) : "n/a",
    peakEstimated: peak ? !peak.measured : false,
    kind: peak ? PEAK_KINDS[peak.kind] : null,
    cpuMillis: cpu?.millis ?? null,
    cpuText: cpu ? cpuTime(cpu.millis, !cpu.measured) : "n/a",
    cpuEstimated: cpu ? !cpu.measured : false,
  };
}

@Component({
  selector: "app-resources",
  imports: [
    PageHeader,
    Status,
    Term,
    HelpLink,
    HxDataTable,
    HxCell,
    HxColumnHeader,
    HxMessage,
    HxSelectButton,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./resources.html",
  styles: `
    h3 {
      margin: var(--h-space-4) 0 var(--h-space-2);
      font-size: var(--h-font-size-md);
    }
    hx-select-button {
      display: block;
      margin: var(--h-space-2) 0;
    }
    .est {
      color: var(--h-tag-warn-color);
    }
  `,
})
export class Resources {
  protected readonly by = signal<By>("session");
  protected readonly groupings = GROUPINGS;
  protected readonly res = analysis<ResourceReport>("resources", () => ({ by: this.by() }));
  protected readonly answer = computed(() => answerOf(this.res));
  private readonly report = computed(() => this.answer()?.data);
  protected readonly empty = computed(() => this.report()?.sessions_with_data === 0);
  protected readonly notes = computed(() => this.report()?.notes ?? []);
  protected readonly without = computed(() => this.report()?.sessions_without_data ?? 0);

  protected readonly sort = nullsLast;
  protected readonly n = number;

  protected readonly rows = computed(() =>
    (this.report()?.rows ?? []).map((r) => ({
      ...values(r),
      key: r.key,
      keyLabel: keyLabel(this.by(), r.key),
      sessions: r.sessions,
      sessionsWithData: r.sessions_with_data,
      samples: r.samples?.count ?? null,
      samplesEstimated: r.samples ? !r.samples.measured : false,
    })),
  );
  protected readonly commands = computed(() =>
    (this.report()?.commands ?? []).map((c) => ({
      ...values(c),
      command: c.command,
      sessions: c.sessions,
    })),
  );

  private readonly valueColumns: HxColumn[] = [
    {
      field: "peakBytes",
      header: "Peak memory",
      title: termTitle("peak-memory"),
      align: "right",
      sortable: true,
    },
    { field: "kind", header: "Counted as", sortable: true },
    {
      field: "cpuMillis",
      header: "CPU time",
      title: termTitle("cpu-time"),
      align: "right",
      sortable: true,
    },
  ];

  protected readonly columns = computed<HxColumn[]>(() => [
    {
      field: "keyLabel",
      header: GROUPINGS.find((g) => g.id === this.by())!.label,
      sortable: true,
      filter: true,
    },
    { field: "sessions", header: "Sessions", align: "right", sortable: true },
    { field: "sessionsWithData", header: "With data", align: "right", sortable: true },
    ...this.valueColumns,
    { field: "samples", header: "Samples", align: "right", sortable: true },
  ]);

  protected readonly commandColumns: HxColumn[] = [
    { field: "command", header: "Command", sortable: true, filter: true },
    { field: "sessions", header: "Sessions", align: "right", sortable: true },
    ...this.valueColumns,
  ];

  /** `hx-select-button` reports an untyped value; only one of the offered options sets the signal. */
  protected selectBy(value: unknown): void {
    const chosen = GROUPINGS.find((g) => g.id === value);
    if (chosen) this.by.set(chosen.id);
  }
}
