import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  signal,
} from "@angular/core";
import { toSignal } from "@angular/core/rxjs-interop";
import { NavigationEnd, Router, RouterLink, RouterOutlet } from "@angular/router";
import {
  HxActivityBar,
  type HxActivityBarItem,
  HxAppShell,
  HxAppToolbar,
  HxStatusBar,
  HxStatusItem,
  HxStatusVersion,
} from "@gravionlabs/helix-app/frame";
import { HX_APP_INFO } from "@gravionlabs/helix-app";
import { HxButton, HxList, HxListRow } from "@gravionlabs/helix-ui";
import { filter, map } from "rxjs";
import { NAV, NAV_SECTIONS, type NavItem, type NavSection } from "./app.routes";
import { FiltersService } from "./core/filters.service";
import { Ipc, SAMPLE_MODE } from "./core/ipc";
import { LoadingService } from "./core/loading.service";
import { ZoomService } from "./core/zoom.service";
import { FilterBar } from "./ui/filter-bar";
import { StatusBar } from "./ui/status-bar";

/** An entry of the activity bar: a section with its views in the sidebar, or one view of its own. */
export interface ShellSection extends HxActivityBarItem {
  readonly icon: string;
  readonly position: "top" | "bottom";
  /** The views the sidebar lists while the entry is selected. */
  readonly items: readonly NavItem[];
  /** An entry of one view (Glossary, Settings) opens its route when it is selected. */
  readonly direct: boolean;
  /** `false` for an entry whose view fills the window without a list beside it (Settings). */
  readonly sidebar: boolean;
}

const ICONS: Record<NavSection, string> = {
  Data: "pi pi-database",
  Optimize: "pi pi-sliders-h",
  Analyze: "pi pi-chart-bar",
};
const VIEW_ICONS: Record<string, string> = { glossary: "pi pi-book", settings: "pi pi-cog" };

/** One entry per section at the top, then every view without a section (Glossary, Settings) at the bottom. */
export const SHELL_SECTIONS: readonly ShellSection[] = [
  ...NAV_SECTIONS.map((section) => ({
    id: section.toLowerCase(),
    label: section,
    icon: ICONS[section],
    position: "top" as const,
    items: NAV.filter((item) => item.group === section),
    direct: false,
    sidebar: true,
  })),
  ...NAV.filter((item) => !item.group).map((item) => ({
    id: item.path,
    label: item.label,
    icon: VIEW_ICONS[item.path] ?? "pi pi-circle",
    position: "bottom" as const,
    items: [item],
    direct: true,
    sidebar: item.path !== "settings",
  })),
];

/** The view a path belongs to: its first segment (`settings/appearance` is `settings`). */
function viewOf(path: string): string {
  return path.split("/")[0];
}

/** The entry of the activity bar that holds the view at `path`. */
export function sectionOf(path: string): ShellSection | undefined {
  const view = viewOf(path);
  return SHELL_SECTIONS.find((section) => section.items.some((item) => item.path === view));
}

@Component({
  selector: "app-root",
  imports: [
    HxAppShell,
    HxAppToolbar,
    HxActivityBar,
    HxStatusBar,
    HxStatusItem,
    HxStatusVersion,
    HxButton,
    HxList,
    HxListRow,
    RouterLink,
    RouterOutlet,
    FilterBar,
    StatusBar,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { "(document:keydown)": "onKeydown($event)" },
  templateUrl: "./app.html",
  styles: `
    :host {
      display: block;
      height: 100%;
    }
    /* The filter bar takes the free width of the toolbar, Refresh stays at the end. */
    app-filter-bar {
      flex: 1 1 auto;
    }
    .refresh {
      flex: 0 0 auto;
      white-space: nowrap;
    }
    .sidebar {
      display: flex;
      flex-direction: column;
      gap: var(--h-space-2);
      padding: var(--h-space-3) var(--h-space-2);
    }
    .sidebar-title {
      margin: 0;
      padding: 0 var(--h-space-2);
      font-size: var(--h-font-size-xs);
      font-weight: 600;
      letter-spacing: 0.04em;
      text-transform: uppercase;
      color: var(--h-text-muted-color);
    }
    .progress {
      position: fixed;
      inset: 0 0 auto 0;
      height: 3px;
      z-index: 1000;
      overflow: hidden;
      background: color-mix(in srgb, var(--h-primary-color) 20%, transparent);
      /* Short loads stay quiet: the bar only appears after a moment. */
      opacity: 0;
      animation: appear 0s 200ms forwards;
    }
    .progress::after {
      content: "";
      display: block;
      width: 35%;
      height: 100%;
      background: var(--h-primary-color);
      animation: slide 1.1s ease-in-out infinite;
    }
    @keyframes appear {
      to {
        opacity: 1;
      }
    }
    @keyframes slide {
      from {
        transform: translateX(-100%);
      }
      to {
        transform: translateX(290%);
      }
    }
  `,
})
export class App {
  protected readonly loading = inject(LoadingService);
  protected readonly zoom = inject(ZoomService);
  private readonly ipc = inject(Ipc);
  private readonly filters = inject(FiltersService);
  private readonly appInfo = inject(HX_APP_INFO);
  private readonly sampleMode = inject(SAMPLE_MODE);
  private readonly router = inject(Router);

  protected readonly sections = SHELL_SECTIONS;

  private readonly url = toSignal(
    this.router.events.pipe(
      filter((event) => event instanceof NavigationEnd),
      map((event) => event.urlAfterRedirects),
    ),
    { initialValue: this.router.url },
  );
  /** The path of the open view, without the slash, query and fragment. */
  protected readonly path = computed(() => this.url().split(/[?#]/)[0].slice(1));

  /**
   * The selected entry of the activity bar. It follows the open view (a deep link, a reload, Back), and
   * a click on a section shows that section's views without leaving the open one.
   */
  protected readonly activeId = linkedSignal<string | null>(
    () => sectionOf(this.path())?.id ?? SHELL_SECTIONS[0].id,
  );
  protected readonly collapsed = signal(false);
  /** Narrower than the shell's default: the view names are short and the views need the width. */
  protected readonly sidebarWidth = signal(200);
  protected readonly activeSection = computed(
    () => SHELL_SECTIONS.find((section) => section.id === this.activeId()) ?? SHELL_SECTIONS[0],
  );
  /** The sidebar is closed by the user, or the selected entry has none. */
  protected readonly sidebarHidden = computed(
    () => this.collapsed() || !this.activeSection().sidebar,
  );

  protected readonly note = this.sampleMode ? "Nothing here is read from your machine." : undefined;
  /** Read once: `provideTauriAppInfo()` fills it before the first render; empty outside Tauri. */
  protected readonly version = this.sampleMode ? null : this.appInfo.version || null;

  /** A section toggles the sidebar like any activity bar view; an entry of one view also opens it. */
  protected select(shell: HxAppShell, id: string): void {
    const section = SHELL_SECTIONS.find((entry) => entry.id === id);
    if (!section?.direct) {
      shell.selectView(id);
      return;
    }
    // Without a sidebar there is nothing to show or to toggle, only the entry to select.
    if (section.sidebar) shell.showView(id);
    else this.activeId.set(id);
    const view = section.items[0].path;
    // A choice of the open entry keeps the page inside it (`settings/<page>`).
    if (viewOf(this.path()) !== view) void this.router.navigateByUrl(`/${view}`);
  }

  /** Returns nothing: Angular prevents the default of an event whose listener returns `false`. */
  protected onKeydown(event: KeyboardEvent): void {
    this.zoom.handleKey(event);
  }

  /** Forgets the sessions the backend kept and runs the open view again. */
  protected async refresh(): Promise<void> {
    if (this.loading.busy()) return;
    try {
      await this.ipc.invoke("refresh");
    } finally {
      this.filters.bump();
    }
  }
}
