import { Ipc } from "../core/ipc";
import type { Answer } from "../core/types";
import { advice, context, skills, tips, unused } from "./skill-reports";
import {
  budgetData,
  callTree,
  cliTools,
  compare,
  costData,
  efficiency,
  flow,
  live,
  overview,
  resources,
  sessions,
  timeline,
  trend,
} from "./usage-reports";

declare global {
  interface Window {
    /** The commands the demo had no answer for; a screenshot run fails on them. */
    __demoFailures?: string[];
  }
}

type Args = Record<string, unknown>;

const SCHEMA_VERSION = 2;

function answer<T>(data: T): Answer<T> {
  return { schema_version: SCHEMA_VERSION, data, warnings: 0, errors: [] };
}

/** The answers by command name. The filters are not applied: the demo always shows its whole history. */
const COMMANDS: Record<string, (args: Args) => unknown> = {
  refresh: () => answer(null),
  time_zones: () => ["UTC"],
  overview: () => answer(overview()),
  skills: () => answer(skills()),
  advice: () => answer(advice()),
  tips: (a) => answer(tips(a["limit"])),
  context: () => answer(context()),
  unused: () => answer(unused()),
  flow: () => answer(flow()),
  budget: () => answer(budgetData()),
  cost: (a) => answer(costData(a["by"], a["whatIf"], a["without"])),
  efficiency: (a) => answer(efficiency(a["by"])),
  resources: (a) => answer(resources(a["by"])),
  trend: () => answer(trend()),
  compare: () => answer(compare()),
  sessions: () => answer(sessions()),
  timeline: (a) => answer(timeline(a["source"], a["id"])),
  live: (a) => answer(live(a["minutes"])),
  call_tree: (a) => answer(callTree(a["source"], a["id"])),
  cli_tools_status: () => answer(cliTools()),
  cli_tools_install: () => answer(cliTools()),
  cli_tools_remove: () => answer(cliTools()),
  export_name: () => "agentlens-export.json",
};

/** An in-memory backend with synthetic data, for screenshots and the live demo. */
export class DemoIpc extends Ipc {
  override async invoke<T>(command: string, args: Args = {}): Promise<T> {
    if (!Object.hasOwn(COMMANDS, command)) {
      (window.__demoFailures ??= []).push(command);
      throw new Error(`the demo has no answer for the command ${command}`);
    }
    // A copy, so a view that changes an answer does not change the next one.
    return structuredClone(COMMANDS[command](args)) as T;
  }
}
