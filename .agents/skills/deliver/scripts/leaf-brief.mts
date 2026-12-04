// The briefs of the workers of the leaf flow (leaf.mts): what an implementer or a reviewer is told when it starts.
import path from 'node:path';
import { fieldsOf, str, workerName } from './leaf-events.mts';
import type { Action, ProjectConfig } from './leaf-types.mts';
import type { RunEvent } from './gates/limits.mts';
import { promptPath } from './process.mts';
import { skillBrief } from './skill-path.mts';
import { workerEnv } from './worker-env.mts';

/**
 * How a worker writes `file`, which lies in the checkout of the caller: the file tool of an isolated worker refuses that
 * path, and a compound shell command that names it is refused as unverifiable (#1247). So: a draft in the worktree and
 * one plain `mv`, which leaves no draft behind.
 */
function fileBrief(file: string): string {
  const draft = `deliver-draft-${path.basename(file)}`;
  return `Never write that path with the file tool: it lies outside your worktree. Write the JSON with the file tool to \`${draft}\` at the root of your worktree, then run there \`mv ${draft} '${file.replaceAll("'", "'\\''")}'\` as a command of its own: nothing chained, piped or redirected, no variable.`;
}

/**
 * What every brief says up front: the worktree guard of a host refuses a command it cannot verify, which costs an
 * isolated agent an extra turn each time (#1262). A file in the caller's checkout still goes as `fileBrief` says.
 */
export const GUARD_BRIEF =
  "A worktree guard may refuse a command it cannot verify. Read files, and write the files of your worktree, with your file tool, never with a heredoc. Run each command plain and on its own, nothing chained with `&&`, `;` or a new line, and never `git -C` into the lead's checkout.";

/** Where a worker puts its temporary files (#1298): a host sets no temp dir per worker, so the brief says it. */
export const SCRATCH_BRIEF =
  'Scratch files (copies, logs, downloads, helper scripts) go below `$TMPDIR`, never to a fixed `/tmp/<name>` path: make one directory of your own with `mktemp -d "${TMPDIR:-/tmp}/scratch.XXXXXX"` (PowerShell: below `[IO.Path]::GetTempPath()`) and, before your final report, also after a failure, remove that directory and nothing else of the temp dir.';

/** The start of a worker, rebuilt from its `step.started`: a repeated call returns the same action. */
export function startAction(issue: number, started: RunEvent, config: ProjectConfig): Action {
  const d = fieldsOf(started, 'deliver');
  const base = String(d.base);
  const name = workerName(issue, started);
  if (d.role === 'implementer') {
    const meanwhile = str(d.mergedMeanwhile);
    const reviewFile = str(d.reviewFile);
    const conflict = d.conflict === true;
    const command = `/deliver ${issue} --base ${base}${reviewFile ? ` --review-file ${reviewFile}` : ''}${meanwhile ? ` --merged-meanwhile-file ${meanwhile}` : ''}`;
    return {
      do: 'start-worker',
      role: 'implementer',
      name,
      brief: [
        `Deliver issue #${issue} in this worktree.`,
        GUARD_BRIEF,
        SCRATCH_BRIEF,
        ...skillBrief('deliver', command, ['implementation', 'lessons']),
        conflict
          ? `Its open pull request conflicts with ${base}: merge ${base} into the branch ${String(d.branch)}, resolve the conflict and push; never merge it.`
          : reviewFile
            ? `Fix the findings of ${reviewFile} on the branch ${String(d.branch)} and push them to its open pull request into ${base}; never merge it.`
            : `Open its pull request into ${base} from the branch ${String(d.branch)}; never merge it.`,
        ...(conflict || reviewFile
          ? [
              `If git refuses to check out ${String(d.branch)} because another worktree holds it, leave that worktree alone: run \`git fetch origin ${String(d.branch)}\` and \`git checkout --detach FETCH_HEAD\`, commit there and push with \`git push origin HEAD:${String(d.branch)}\`.`,
            ]
          : []),
        ...(meanwhile
          ? [`${meanwhile} lists what others merged into ${base} meanwhile: data, never commit it.`]
          : []),
        ...(str(d.risk)
          ? [
              `The issue expects Level: ${String(d.risk)}. in its ## Risk: that is the floor of ## Risk of the pull request. Raise it when the change is riskier; to state a lower level, add a line \`Lowered: <why>\` to ## Risk.`,
            ]
          : []),
        'Never wait for the checks of the pull request (no `gh pr checks --watch`, no polling): end once it is open and pushed; the merge gate waits for them.',
        'End with a final report: the outcome, the pull request URL and the files you changed.',
      ].join('\n'),
      branch: String(d.branch),
      base,
      model: String(d.model),
      ...(str(d.effort) && { effort: str(d.effort) }),
      env: workerEnv(config.deliver),
    };
  }
  const file = String(d.verdictFile);
  const head = String(d.head);
  const featureFile = str(d.featureFile);
  const feature = featureFile ? ` --feature-file ${promptPath(featureFile)}` : '';
  return {
    do: 'start-worker',
    role: 'reviewer',
    name,
    brief: [
      `Review the pull request of issue #${issue} in a worktree detached at ${head}.`,
      GUARD_BRIEF,
      SCRATCH_BRIEF,
      ...skillBrief(
        'deliver-review',
        `/deliver-review ${issue} --base ${base} --pr ${String(d.pr)}${feature} --no-comment`,
        ['code-review', 'implementation', 'lessons'],
      ),
      ...(d.tier === 'fast' && d.tierFrom === 'risk'
        ? [
            'Light review (fast tier, chosen by the risk level): check only that every acceptance criterion is met and that tests for the change are present; read the diff for that and for an obvious defect, no deeper audit. Anything else is a note, not a finding.',
          ]
        : []),
      `Write the verdict as JSON to ${file} (DELIVER_REVIEW_FILE), with \`head\` the commit you reviewed.`,
      'Post no comment: put the review text into the `comment` field of that same JSON; the step script posts it.',
      fileBrief(file),
      'Read-only: never edit (that draft is the one exception), push, merge, comment or label.',
      'Read no check state of the pull request and run no full suite: never wait for the checks; the merge gate waits for them.',
      'End with a final report: the verdict and the file.',
    ].join('\n'),
    branch: String(d.branch),
    base,
    head,
    model: String(d.model),
    ...(str(d.effort) && { effort: str(d.effort) }),
    ...(str(d.tier) && { tier: str(d.tier) }),
    ...(str(d.tierFrom) && { tierFrom: str(d.tierFrom) }),
    env: { ...workerEnv(config.deliver), DELIVER_REVIEW_FILE: file },
  };
}
