#!/usr/bin/env node
// The run report of a deliver run (#1367): `report.md` next to the events of a run, a Mermaid flow per leaf (implement,
// review rounds, fix rounds, then merge, hand-over or stop; each worker node with role, model, minutes, tokens and
// cost) and the totals per role, per leaf and for the run, with the caller's own cost. It is rendered from the events
// of the run alone (no network, no tracker), so `node run-report.mts --run <run> [--events <dir>]` renders an old
// run again. What the host did not measure is `n/a`, an estimate is marked `~`, a sum with a missing part `≥`.
//
// Sources, all in the run file `<events>/<run>.jsonl`: `step.started` (`deliver.role`, `deliver.model`), the
// `step.finished` with `deliver.worker` (#1365: harness, model, seconds, usage), `deliver.merged`, `deliver.handover`,
// `deliver.aside`, `task.finished` and the `deliver.lead` of `run.finished`. The report is written to
// `<events>/<run>/report.md`; the retention of run files only deletes `*.jsonl`, so the folder stays.
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { eventsDirectory } from './event-dir.mts';
import { type RunEvent, readRunEvents } from './gates/limits.mts';
import { type Measured, type Usage, plain, usageOf } from './worker-record.mts';

type Body = Record<string, unknown>;
const fieldsOf = (event: RunEvent | undefined, key: string): Body =>
  (event?.[key] && typeof event[key] === 'object' ? event[key] : {}) as Body;
const stepName = (event: RunEvent): string => String(fieldsOf(event, 'step').name ?? '');
const seqOf = (event: RunEvent | undefined): number => Number(event?.seq) || 0;

/** A sum of one measure: `known` of `of` parts were measured, `estimated` when one of them was only estimated. */
type Sum = { value: number; known: number; of: number; estimated: boolean };
const empty = (): Sum => ({ value: 0, known: 0, of: 0, estimated: false });

function add(sum: Sum, part: Measured | undefined): void {
  sum.of += 1;
  if (!part) return;
  sum.known += 1;
  sum.value += part.value;
  if (part.basis === 'estimated') sum.estimated = true;
}

/** Tokens of one session: input, output and cache together; a part that is absent is no measurement of the whole. */
function tokensOf(usage: Usage | undefined): Measured | undefined {
  const parts = [usage?.input, usage?.output, usage?.cache].filter((p): p is Measured => !!p);
  if (parts.length === 0) return undefined;
  return {
    value: parts.reduce((total, p) => total + p.value, 0),
    basis: parts.some((p) => p.basis === 'estimated') ? 'estimated' : 'measured',
  };
}

const number = (value: number, digits = 0): string =>
  value.toLocaleString('en-US', { maximumFractionDigits: digits, minimumFractionDigits: 0 });
const mark = (estimated: boolean) => (estimated ? '~' : '');

function showTokens(part: Measured | undefined): string {
  return part ? `${mark(part.basis === 'estimated')}${number(part.value)}` : 'n/a';
}
function showCost(part: Measured | undefined): string {
  return part ? `${mark(part.basis === 'estimated')}$${part.value.toFixed(2)}` : 'n/a';
}
function showSum(sum: Sum, format: (value: number) => string): string {
  if (sum.known === 0) return 'n/a';
  return `${sum.known < sum.of ? '≥' : ''}${mark(sum.estimated)}${format(sum.value)}`;
}
const minutes = (seconds: number | undefined): string =>
  seconds === undefined ? 'n/a' : `${number(seconds / 60, 1)} min`;

/** One worker step of a leaf. */
type Node = {
  step: string;
  role: string;
  model?: string;
  seconds?: number;
  usage?: Usage;
  /** A second start of the same step. */
  attempt: number;
  measured: boolean;
};

type Leaf = {
  issue: number;
  nodes: Node[];
  /** How the leaf flow ended; `undefined`: it did not end in this run. */
  end?: { kind: 'merged' | 'handover' | 'stop'; text: string };
  merged: boolean;
};

/** `leaf.mts` writes these without a `task`: they name the leaf in `deliver.issue`. */
const ISSUE_EVENTS = new Set(['deliver.merged', 'deliver.handover', 'deliver.aside']);

function leavesOf(events: RunEvent[]): Leaf[] {
  const byIssue = new Map<number, RunEvent[]>();
  for (const event of events) {
    const named = Number(fieldsOf(event, 'deliver').issue);
    const issue = ISSUE_EVENTS.has(String(event.type))
      ? Number.isInteger(named) && named > 0
        ? named
        : undefined
      : Number(/^issue-([1-9]\d*)$/.exec(String(event.task ?? ''))?.[1]) || undefined;
    if (!issue) continue;
    const list = byIssue.get(issue) ?? [];
    list.push(event);
    byIssue.set(issue, list);
  }
  return [...byIssue.entries()].map(([issue, own]) => {
    const tries = new Map<string, number>();
    const nodes: Node[] = [];
    for (const started of own.filter((e) => e.type === 'step.started')) {
      const d = fieldsOf(started, 'deliver');
      const step = stepName(started);
      if (!d.role) continue;
      const attempt = (tries.get(step) ?? 0) + 1;
      tries.set(step, attempt);
      // a retry writes a second `step.started` and no `step.finished` for the failed try: the search ends there
      const next = own.find(
        (e) => e.type === 'step.started' && stepName(e) === step && seqOf(e) > seqOf(started),
      );
      const finished = own.find(
        (e) =>
          e.type === 'step.finished' &&
          stepName(e) === step &&
          seqOf(e) > seqOf(started) &&
          (!next || seqOf(e) < seqOf(next)),
      );
      const worker = fieldsOf(finished, 'deliver').worker as Body | undefined;
      const usage = usageOf(worker?.usage);
      nodes.push({
        step,
        role: String(d.role),
        model: plain(worker?.model) ?? plain(d.model),
        ...(typeof worker?.seconds === 'number' && Number.isFinite(worker.seconds)
          ? { seconds: worker.seconds }
          : {}),
        ...(usage && { usage }),
        attempt,
        measured: !!worker,
      });
    }
    const type = (name: string) => own.filter((e) => e.type === name);
    const merged = type('deliver.merged').length > 0;
    const handed = [...type('deliver.handover'), ...type('deliver.aside')].sort(
      (a, b) => seqOf(a) - seqOf(b),
    );
    const done = type('task.finished').at(-1);
    let end: Leaf['end'];
    if (merged) end = { kind: 'merged', text: 'merged' };
    else if (handed.length > 0) {
      const last = handed.at(-1)!;
      const cls = plain(fieldsOf(last, 'deliver').class) ?? 'failed';
      end = {
        kind: last.type === 'deliver.handover' ? 'handover' : 'stop',
        text: `${last.type === 'deliver.handover' ? 'hand-over' : 'stop'}: ${cls}`,
      };
    } else if (done) {
      const cls = plain(fieldsOf(done, 'deliver').class);
      end = { kind: 'stop', text: `stop${cls ? `: ${cls}` : ''}` };
    }
    return { issue, nodes, end, merged };
  });
}

/** The label of a node: Mermaid text in quotes, no quote or markup left in it. */
const clean = (text: string): string =>
  text
    .replace(/["<>`|\\]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();

function nodeLabel(node: Node): string {
  const name = node.attempt > 1 ? `${node.step} (try ${node.attempt})` : node.step;
  const lines = [
    `${name}: ${node.role}`,
    `${node.model ?? 'n/a'} · ${minutes(node.measured ? node.seconds : undefined)}`,
    `${showTokens(tokensOf(node.usage))} tokens · ${showCost(node.usage?.cost)}`,
  ];
  return lines.map(clean).join('<br/>');
}

function flowOf(leaf: Leaf): string {
  const lines = ['flowchart LR'];
  const ids: string[] = [];
  leaf.nodes.forEach((node, i) => {
    ids.push(`n${i}`);
    lines.push(`  n${i}["${nodeLabel(node)}"]`);
  });
  if (leaf.end) {
    ids.push('fin');
    const [open, close] = leaf.end.kind === 'merged' ? ['((', '))'] : ['{{', '}}'];
    lines.push(`  fin${open}"${clean(leaf.end.text)}"${close}`);
  }
  if (ids.length > 1) lines.push(`  ${ids.join(' --> ')}`);
  return lines.join('\n');
}

type Row = { name: string; steps: number; seconds: Sum; tokens: Sum; cost: Sum };
const row = (name: string): Row => ({
  name,
  steps: 0,
  seconds: empty(),
  tokens: empty(),
  cost: empty(),
});

function addNode(into: Row, node: Node): void {
  into.steps += 1;
  add(
    into.seconds,
    node.measured && node.seconds !== undefined
      ? { value: node.seconds, basis: 'measured' }
      : undefined,
  );
  add(into.tokens, tokensOf(node.usage));
  add(into.cost, node.usage?.cost);
}

function addRow(into: Row, other: Row): void {
  into.steps += other.steps;
  for (const key of ['seconds', 'tokens', 'cost'] as const) {
    into[key].value += other[key].value;
    into[key].known += other[key].known;
    into[key].of += other[key].of;
    into[key].estimated ||= other[key].estimated;
  }
}

function table(rows: Row[]): string {
  const lines = ['| | Steps | Time | Tokens | Cost |', '| :-- | --: | --: | --: | --: |'];
  for (const r of rows)
    lines.push(
      `| ${r.name} | ${r.steps} | ${showSum(r.seconds, (v) => minutes(v))} | ${showSum(r.tokens, (v) => number(v))} | ${showSum(r.cost, (v) => `$${v.toFixed(2)}`)} |`,
    );
  return lines.join('\n');
}

/** The report of a run, from its events. */
export function renderReport(events: RunEvent[], run: string): string {
  const leaves = leavesOf(events);
  const finished = events.filter((e) => e.type === 'run.finished').at(-1);
  const leadRaw = fieldsOf(finished, 'deliver').lead as Body | undefined;
  const lead = {
    model: plain(leadRaw?.model),
    harness: plain(leadRaw?.harness),
    session: plain(leadRaw?.session),
    usage: usageOf(leadRaw?.usage),
  };

  const out: string[] = [`# Run report ${clean(run)}`, ''];
  if (finished)
    out.push(
      `Outcome: ${clean(String(finished.outcome ?? 'n/a'))}${finished.text ? `: ${clean(String(finished.text))}` : ''}`,
      '',
    );
  out.push(
    'Cost and tokens are as the host or agentlens reported them: `n/a` is not measured, `~` an estimate, `≥` a sum with a part that is not measured. Tokens are input, output and cache together.',
    '',
  );

  const perRole = new Map<string, Row>();
  const perLeaf: Row[] = [];
  for (const leaf of leaves) {
    out.push(`## #${leaf.issue}`, '');
    out.push(
      leaf.nodes.length ? '```mermaid' : '',
      leaf.nodes.length ? flowOf(leaf) : '_No worker step in this run._',
    );
    if (leaf.nodes.length) out.push('```');
    out.push('');
    const total = row(`#${leaf.issue}`);
    for (const node of leaf.nodes) {
      addNode(total, node);
      const role = perRole.get(node.role) ?? row(node.role);
      addNode(role, node);
      perRole.set(node.role, role);
    }
    perLeaf.push(total);
  }
  if (leaves.length === 0) out.push('_No leaf in this run._', '');

  const leadRow = row('lead');
  leadRow.steps = leadRaw ? 1 : 0;
  add(leadRow.tokens, tokensOf(lead.usage));
  add(leadRow.cost, lead.usage?.cost);
  const runRow = row('run');
  for (const r of perLeaf) addRow(runRow, r);
  addRow(runRow, { ...leadRow, seconds: empty() });

  out.push('## Totals', '', '### Per role', '', table([...perRole.values(), leadRow]), '');
  out.push('### Per leaf', '', table(perLeaf.length ? perLeaf : [row('none')]), '');
  out.push('### Run', '', table([runRow]), '');
  const peak = lead.usage?.context;
  out.push(
    `Lead: ${[lead.model, lead.harness].filter(Boolean).join(' on ') || 'n/a'}${lead.session ? `, session ${lead.session}` : ''}; cost ${showCost(lead.usage?.cost)}; peak context ${peak ? `${mark(peak.basis === 'estimated')}${number(peak.value)} tokens` : 'n/a'}.`,
    '',
  );
  return `${out.join('\n')}`;
}

/** Writes `<events>/<run>/report.md` from the run file; returns its path, `undefined` when the run has no events. */
export function writeReport(events: string, run: string): string | undefined {
  const all = readRunEvents(events, run);
  if (!all || all.length === 0) return undefined;
  const file = path.join(events, run, 'report.md');
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, renderReport(all, run));
  return file;
}

if (process.argv[1] && process.argv[1] === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: { run: { type: 'string' }, events: { type: 'string' } },
  });
  const events = values.events ?? eventsDirectory();
  if (!values.run || !events) {
    console.error('usage: run-report.mts --run <run> [--events <dir>]');
    process.exit(64);
  }
  const file = writeReport(events, values.run);
  if (!file) {
    console.error(`no events of run ${values.run} in ${events}`);
    process.exit(1);
  }
  console.log(file);
}
