import { Component, EventEmitter, Input, Output } from "@angular/core";
import { HxButton } from "@gravionlabs/helix-ui";

/** `app-status` for specs of a parent: JIT cannot bind the signal inputs of the real one. */
@Component({
  selector: "app-status",
  imports: [HxButton],
  templateUrl: "./status.testing.html",
})
export class StatusStub {
  @Input() loading = false;
  @Input() error: unknown;
  @Input() warnings = 0;
  @Input() errors: string[] = [];
  @Output() readonly retry = new EventEmitter<void>();

  message(): string {
    return this.error instanceof Error ? this.error.message : String(this.error);
  }
}
