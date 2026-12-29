import { ChangeDetectionStrategy, Component, inject, input, signal } from "@angular/core";
import { RouterLink } from "@angular/router";
import { HxButton, HxPageHeader } from "@gravionlabs/helix-ui";
import { FiltersService } from "../core/filters.service";
import type { ExportFormat } from "../core/export.service";
import { ExportMenu } from "./export-menu";

/** Title and a one-line summary; the longer explanation is folded away behind “Explain”. */
@Component({
  selector: "app-page-header",
  imports: [RouterLink, ExportMenu, HxPageHeader, HxButton],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./page-header.html",
  styles: `
    hx-page-header {
      margin-bottom: 4px;
    }
    /*
     * Helix styles its title in a cascade layer, so the app's \`h2\` rule (styles.css) would win over
     * it; the title of a view keeps the size and margin of a page header.
     */
    hx-page-header ::ng-deep .hx-page-header-title {
      margin: 0;
      font-size: var(--h-font-size-2xl);
    }
    .actions {
      display: flex;
      align-items: center;
      gap: 14px;
    }
    .window {
      color: var(--h-text-muted-color);
      font-size: var(--h-font-size-sm);
    }
    .details {
      margin: 8px 0;
      padding: 8px 14px;
      background: var(--h-surface-card);
      border: 1px solid var(--h-border-panel);
      border-left: 3px solid var(--h-primary-color);
      border-radius: 6px;
      color: var(--h-text-muted-color);
      font-size: var(--h-font-size-sm);
    }
    .details ::ng-deep p {
      margin: 4px 0;
    }
    .more {
      display: inline-block;
      margin-top: 4px;
      font-size: var(--h-font-size-sm);
      color: var(--h-primary-color);
    }
  `,
})
export class PageHeader {
  readonly title = input.required<string>();
  readonly summary = input.required<string>();
  /** The view to offer an export for (the name of its backend analysis); none shows no menu. */
  readonly exportView = input<string>();
  readonly exportFormats = input<ExportFormat[]>(["json"]);
  readonly exportOptions = input<Record<string, unknown>>();
  /** What the header says instead of the period of the filter bar, for a view it does not apply to. */
  readonly period = input<string>();
  protected readonly filters = inject(FiltersService);
  protected readonly open = signal(false);
}
