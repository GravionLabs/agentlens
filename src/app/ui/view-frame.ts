import { ChangeDetectionStrategy, Component, inject } from "@angular/core";
import { RouterOutlet } from "@angular/router";
import { LoadingService } from "../core/loading.service";

/**
 * The page the views render in, the content of the shell: the open view, busy while it loads. It is the
 * scroll region of the content panel. The filters sit in the toolbar of the shell.
 */
@Component({
  selector: "app-view-frame",
  imports: [RouterOutlet],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./view-frame.html",
  styles: `
    :host {
      display: block;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: auto;
    }
    main {
      min-width: 0;
      padding: var(--h-space-4) var(--h-space-6) var(--h-space-6);
    }
  `,
})
export class ViewFrame {
  protected readonly loading = inject(LoadingService);
}
