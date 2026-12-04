#!/usr/bin/env node
// Sync-AgentLabels: creates the missing `agent:*` labels of the repository with their color and description.
// Idempotent: an existing label is left as it is. `node sync-labels.mts` in the checkout; the loop calls it at start.
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { READINESS_LABELS, STAGES, STAGE_LABELS, labelOf } from './stage.mts';

/** The label of a merged pull request whose level is above its ready issue's (#1427). */
export const RISK_RAISED = 'risk-raised';
const RISK_RAISED_LABEL = {
  name: RISK_RAISED,
  color: 'e99695',
  description: 'Merged by the loop at a risk above the level of its ready issue',
};

/** Runs `gh` with these arguments and returns its output. */
export type Gh = (...args: string[]) => string;

/** Returns the names of the labels it created: the `agent:*` ones, the readiness labels, then `risk-raised`. */
export function syncLabels(gh: Gh, repo: string): string[] {
  // gh prints nothing (exit 0) when the repository has no label
  const output = gh('label', 'list', '--repo', repo, '--limit', '500', '--json', 'name');
  const list = (output.trim() ? JSON.parse(output) : []) as { name: string }[];
  const present = new Set(list.map((label) => label.name.toLowerCase()));
  const created: string[] = [];
  const missing = [
    ...STAGES.map((stage) => ({ name: labelOf(stage), ...STAGE_LABELS[stage] })),
    ...Object.entries(READINESS_LABELS).map(([name, meta]) => ({ name, ...meta })),
    RISK_RAISED_LABEL,
  ];
  for (const { name, color, description } of missing) {
    if (present.has(name.toLowerCase())) continue;
    try {
      gh('label', 'create', name, '--repo', repo, '--color', color, '--description', description);
      created.push(name);
    } catch (error) {
      // created by another run since the list was read
      if (!/already exists/i.test(String((error as { stderr?: string }).stderr))) throw error;
    }
  }
  return created;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const gh: Gh = (...args) =>
    execFileSync('gh', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  try {
    const repo = gh('repo', 'view', '--json', 'nameWithOwner', '-q', '.nameWithOwner');
    const created = syncLabels(gh, repo);
    console.log(
      created.length
        ? `created in ${repo}: ${created.join(', ')}`
        : `${repo} has all agent:* labels`,
    );
  } catch (error) {
    const e = error as { stderr?: string; message: string };
    console.error(`sync-labels: ${String(e.stderr || e.message).trim()}`);
    process.exit(1);
  }
}
