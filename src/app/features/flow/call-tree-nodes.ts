// The pure part of the call tree view: the nodes of `hx-tree`, their start state and their labels.
import type { HxTreeNode } from "@gravionlabs/helix-ui";
import { cpuTime, exactTokens, number, tokens, usd } from "../../core/format";
import type { CallNode, CallTree } from "../../core/types";

/** At the start a node is open down to this depth (the root is 0). */
export const OPEN_DEPTH = 2;

/** At the start a node with more children than this is closed (the root is always open). */
export const MAX_OPEN_CHILDREN = 50;

/** The figures of an agent or a run, ready to show. */
export interface Figures {
  model: string;
  requests: string;
  tokens: string;
  /** The exact count while `tokens` is rounded. */
  tokensTip: string | null;
  tokensEstimated: boolean;
  cost: string;
  costEstimated: boolean;
  duration: string;
}

export interface TreeRow {
  /** The text next to the name that says what the row is; `null` when the name says it. */
  kind: string | null;
  /** Only the agent and its runs have figures of their own. */
  figures: Figures | null;
  /** Detail rows: count, failed calls, duration. */
  details: string[];
  /** The estimated size of a loaded skill (never measured). */
  estimate: string | null;
  callerUnknown: boolean;
}

function isRun(n: CallNode): boolean {
  return n.kind === "agent" || n.kind === "forked-skill";
}

/** The name of a row: the agent type or skill, the tool, or else what the node is. */
export function nodeName(n: CallNode): string {
  switch (n.kind) {
    case "main":
      return "main";
    case "agent":
      return n.agent_type ?? n.role;
    case "forked-skill":
      return n.role;
    case "skill-load":
      return n.name ?? "Skill loads";
    case "compaction":
      return "Compaction";
    case "tool-calls":
      return n.name ?? "Tool calls";
    default:
      return n.kind;
  }
}

function figures(n: CallNode): Figures {
  const total = n.input + n.cache_read + n.cache_write + n.output;
  const cost = n.usd_measured + n.usd_estimated;
  return {
    model: n.model ?? "n/a",
    requests: number(n.requests),
    tokens: tokens(total, !n.measured),
    tokensTip: exactTokens(total),
    tokensEstimated: !n.measured,
    // Without any price: n/a, as on the command line.
    cost: n.unpriced_requests > 0 && cost === 0 ? "n/a" : usd(cost, n.usd_estimated > 0),
    costEstimated: n.usd_estimated > 0,
    duration: n.duration_ms === null ? "n/a" : cpuTime(n.duration_ms),
  };
}

export function treeRow(n: CallNode): TreeRow {
  const own = n.kind === "main" || isRun(n);
  const details: string[] = [];
  let kind: string | null = null;
  if (n.kind === "forked-skill") kind = "forked skill";
  if (n.kind === "skill-load") kind = "skill load";
  if (n.kind === "tool-calls") kind = "tool calls";
  if (n.kind === "skill-load" || n.kind === "compaction" || n.kind === "tool-calls") {
    // A compaction carries no count: it is one.
    details.push(`${number(n.count ?? 1)}×`);
    if (n.failed) details.push(`${number(n.failed)} failed`);
    if (n.duration_ms !== null) details.push(cpuTime(n.duration_ms));
  }
  return {
    kind,
    figures: own ? figures(n) : null,
    details,
    estimate:
      n.tokens_estimated === undefined ? null : `${tokens(n.tokens_estimated, true)} tokens`,
    callerUnknown: !n.linked,
  };
}

/**
 * The nodes of the tree. A key holds the source, the session and, for a run, its agent id, else the
 * place below its parent: `hx-tree` takes `expanded` only when it sees a key for the first time.
 */
export function treeNodes(tree: CallTree): HxTreeNode<TreeRow>[] {
  const prefix = `${tree.source}|${tree.session}`;
  const build = (n: CallNode, key: string, depth: number): HxTreeNode<TreeRow> => ({
    key,
    label: nodeName(n),
    data: treeRow(n),
    expanded: depth === 0 || (depth <= OPEN_DEPTH && n.children.length <= MAX_OPEN_CHILDREN),
    children: n.children.map((c, i) =>
      build(c, c.agent_id !== null ? `${prefix}|run|${c.agent_id}` : `${key}/${i}`, depth + 1),
    ),
  });
  return [build(tree.root, `${prefix}|root`, 0)];
}

export function hasRuns(n: CallNode): boolean {
  return n.children.some((c) => isRun(c) || hasRuns(c));
}

export function hasUnknownCaller(n: CallNode): boolean {
  return !n.linked || n.children.some(hasUnknownCaller);
}

export function countNodes(n: CallNode): number {
  return n.children.reduce((sum, c) => sum + countNodes(c), 1);
}
