import { ChangeDetectionStrategy, Component, computed, inject } from "@angular/core";
import { HxUpdateService } from "@gravionlabs/helix-app";
import { HxButton, HxMessage } from "@gravionlabs/helix-ui";

/**
 * The update check in the status bar: a button, and what the check found. It checks only when the user clicks:
 * nothing calls `HxUpdateService.start()`.
 */
@Component({
  selector: "app-update-status",
  imports: [HxButton, HxMessage],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./update-status.html",
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }
    .detail {
      user-select: text;
      cursor: text;
      overflow-wrap: anywhere;
      max-width: 40ch;
      max-height: 1.5em;
      white-space: normal;
      overflow-y: auto;
      display: inline-block;
      vertical-align: top;
    }
  `,
})
export class UpdateStatus {
  protected readonly updates = inject(HxUpdateService);
  protected readonly state = this.updates.state;
  protected readonly busy = computed(() =>
    ["checking", "installing"].includes(this.state().status),
  );
  /** The failed step, or null when nothing failed. */
  protected readonly failed = computed(() => {
    const state = this.state();
    return state.status === "error" ? state.step : null;
  });
  protected readonly message = computed(() => {
    const state = this.state();
    return state.status === "error" ? state.message : "";
  });
  /** The download progress while installing, when its size is known. */
  protected readonly percent = computed(() => {
    const state = this.state();
    return state.status === "installing" ? state.percent : null;
  });
  /** A new check is not offered while an update is pending: installing (or retrying it) is the way forward. */
  protected readonly showCheck = computed(
    () => !["available", "installing"].includes(this.state().status) && this.failed() !== "install",
  );

  protected check(): void {
    void this.updates.check();
  }

  /** Installs the update found by the check, also as the retry after a failed install. */
  protected install(): void {
    void this.updates.installAndRestart();
  }
}
