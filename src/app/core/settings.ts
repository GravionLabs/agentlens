import {
  DestroyRef,
  EnvironmentProviders,
  inject,
  makeEnvironmentProviders,
  provideEnvironmentInitializer,
} from "@angular/core";
import { HxSettingsRegistry, HxSettingsSection, provideHxSettings } from "@gravionlabs/helix-app";
import { LIVE_MINUTES, LiveService } from "./live.service";
import { TimeZoneService } from "./time-zone.service";
import { TokenFormatService } from "./token-format.service";
import { ZOOM_MAX, ZOOM_MIN, ZOOM_STEP, ZoomService } from "./zoom.service";

const GROUP = "agentlens";

const percent = (factor: number): number => Math.round(factor * 100);

/** "Interface size" on the Appearance page: the zoom of the status bar and of Ctrl +/-. */
function sizeSection(zoom: ZoomService): HxSettingsSection {
  return {
    id: "interface-size",
    title: "Interface size",
    items: [
      {
        id: "size",
        kind: "number",
        label: "Size",
        description: "Scales the whole interface, in percent. Ctrl +, Ctrl - and Ctrl 0 work too.",
        keywords: ["zoom", "scale"],
        min: percent(ZOOM_MIN),
        max: percent(ZOOM_MAX),
        step: percent(ZOOM_STEP),
        get: () => percent(zoom.factor()),
        set: (value) => zoom.setFactor(value / 100),
      },
      {
        id: "size-reset",
        kind: "action",
        label: "Reset size",
        keywords: ["zoom"],
        buttonLabel: "Reset to 100%",
        disabled: () => zoom.factor() === 1,
        run: () => zoom.reset(),
      },
    ],
  };
}

function numbersSection(format: TokenFormatService): HxSettingsSection {
  return {
    id: "numbers",
    title: "Numbers",
    items: [
      {
        id: "token-counts",
        kind: "segmented",
        label: "Token counts",
        description:
          "Show token counts in full (2,114,305) or rounded (2.11 M). Exports keep exact numbers.",
        options: [
          { value: "full", label: "Full (2,114,305)" },
          { value: "rounded", label: "Rounded (2.11 M)" },
        ],
        get: () => format.mode(),
        set: (value) => format.set(value === "rounded" ? "rounded" : "full"),
      },
    ],
  };
}

function timeSection(timeZone: TimeZoneService): HxSettingsSection {
  return {
    id: "time",
    title: "Time",
    items: [
      {
        id: "time-zone",
        kind: "select",
        label: "Time zone",
        description: "The zone of every time and day, and of dates in the filters.",
        keywords: ["utc", "date"],
        options: [
          { value: "", label: "System (default)" },
          ...timeZone.names().map((name) => ({ value: name, label: name })),
        ],
        disabled: () => timeZone.pinned,
        disabledReason: () => (timeZone.pinned ? "The demo keeps its own time zone." : undefined),
        get: () => timeZone.zone() ?? "",
        set: (value) => timeZone.set(value),
      },
    ],
  };
}

function liveSection(live: LiveService): HxSettingsSection {
  return {
    id: "live",
    title: "Live view",
    items: [
      {
        id: "live-minutes",
        kind: "segmented",
        label: "Live view: minutes",
        description: "The Live view lists the sessions with activity in this many last minutes.",
        keywords: ["session", "running"],
        options: LIVE_MINUTES.map((m) => ({ value: String(m), label: String(m) })),
        get: () => String(live.minutes()),
        set: (value) => live.set(Number(value)),
      },
    ],
  };
}

/**
 * The settings of the app: the shared helix pages with the interface size on Appearance, and the
 * group "AgentLens" with the page "Display". Every value saves on change, through the service that
 * the status bar uses too.
 */
export function provideAppSettings(): EnvironmentProviders {
  // helix reads the extra sections outside an injection context, when the page is shown or searched.
  let zoom: ZoomService;
  return makeEnvironmentProviders([
    provideHxSettings({ appearance: { extraSections: () => [sizeSection(zoom)] } }),
    provideEnvironmentInitializer(() => {
      zoom = inject(ZoomService);
      const format = inject(TokenFormatService);
      const timeZone = inject(TimeZoneService);
      timeZone.load();
      const live = inject(LiveService);
      const registry = inject(HxSettingsRegistry);
      const removeGroup = registry.registerGroup({ id: GROUP, title: "AgentLens", order: 100 });
      const removePage = registry.registerPage({
        id: "display",
        group: GROUP,
        title: "Display",
        sections: () => [numbersSection(format), timeSection(timeZone), liveSection(live)],
      });
      inject(DestroyRef).onDestroy(() => {
        removePage();
        removeGroup();
      });
    }),
  ]);
}
