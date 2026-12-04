#!/usr/bin/env node
// Gate `objective-next [--owner <owner>] [--repo <owner>/<repo>] [--json]` (references/gates.md): the open Objectives
// of an owner with one state each, and the current one. Reads through the tracker; nothing starts.
import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { isRepository, objectiveQueue } from '../objective.mts';
import { UsageError, gateMain } from './result.mts';
import { trackerOf } from './objective-plan.mts';

const USAGE = 'objective-next [--owner <owner>] [--repo <owner>/<repo>] [--json]';
const OWNER = /^[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?$/;

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await gateMain(async (args) => {
    const { values, positionals } = parseArgs({
      args,
      // the result is JSON in any case
      options: { owner: { type: 'string' }, repo: { type: 'string' }, json: { type: 'boolean' } },
      allowPositionals: true,
    });
    if (positionals.length) throw new UsageError(USAGE);
    if (values.repo !== undefined && !isRepository(values.repo)) throw new UsageError(USAGE);
    if (values.owner !== undefined && !OWNER.test(values.owner)) throw new UsageError(USAGE);
    const tracker = await trackerOf(values.repo);
    const repo = values.repo ?? tracker.repo;
    const owner = values.owner ?? (repo.split('/')[0] as string);
    const queue = objectiveQueue(owner, tracker, repo);
    const evidence = { ...queue, repo };
    if (!queue.current)
      return {
        result: 'fail',
        reason: `no ready Objective of ${owner}: ${queue.objectives.length} open, ${queue.unreadable.length} unreadable`,
        evidence,
      };
    const ready = queue.objectives.filter((entry) => entry.state === 'ready').length;
    return {
      result: 'pass',
      reason: `current Objective ${queue.current.objective}: ${ready} ready of ${queue.objectives.length} open`,
      evidence,
    };
  });
}
