import { ChangeDetectionStrategy, Component, inject, signal } from "@angular/core";
import { toSignal } from "@angular/core/rxjs-interop";
import { ActivatedRoute, Router } from "@angular/router";
import { HxSettingsView } from "@gravionlabs/helix-app";
import { map } from "rxjs";

const COLLAPSED_KEY = "agentlens.settings.collapsed";

/**
 * The settings route: the shared settings view of helix-app. The page is the route parameter, so a
 * page has its own link and Back works; the closed groups are remembered between runs.
 */
@Component({
  selector: "app-settings",
  imports: [HxSettingsView],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: "./settings.html",
  styles: `
    :host {
      display: flex;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      /*
       * The shared settings pages look as in helix: its font and line height, not the app-wide
       * ones of styles.css and helix-theme.css, which would make every control and tree row taller.
       * A UI font chosen on the Appearance page (--hx-font-family) still wins. The headings
       * (styles/base.css) take their font from --helix-font-display, not from the host.
       */
      --helix-font-display: var(--hx-font-family, var(--h-font-family-sans));
      font-family: var(--helix-font-display);
      line-height: 1.2;
    }
  `,
})
export class Settings {
  private readonly router = inject(Router);

  /** The `:page` parameter; empty without one, and the view then shows the first page. */
  protected readonly page = toSignal(
    inject(ActivatedRoute).paramMap.pipe(map((params) => params.get("page") ?? "")),
    { requireSync: true },
  );
  /** The ids of the closed groups. */
  protected readonly collapsed = signal(readCollapsed());

  protected selectPage(page: string): void {
    void this.router.navigate(["/settings", page]);
  }

  protected setCollapsed(ids: readonly string[]): void {
    this.collapsed.set(ids);
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify(ids));
    } catch {
      // The storage can be unavailable; the groups then stay closed until the view is left.
    }
  }
}

function readCollapsed(): readonly string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    return Array.isArray(stored) ? stored.filter((id) => typeof id === "string") : [];
  } catch {
    return [];
  }
}
