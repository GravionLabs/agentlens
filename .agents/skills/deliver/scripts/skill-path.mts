// The skill files of the installation the leaf flow runs from (#1243). A worker cannot invoke `deliver` or
// `deliver-review` (they set `disable-model-invocation`), and a brief is not expanded as a slash command, so the brief
// names the absolute `SKILL.md` of each skill next to `deliver`: a worker never picks another, older copy it finds on
// disk. A missing skill stops the step (`fail`) before a worker starts. Two layouts: a checkout
// (`skills/<group>/<name>/`) and a flat installation (`<root>/<name>/`).
import { existsSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** The directory of the skill `deliver` (this file is `<it>/scripts/skill-path.mts`). */
export const SKILL_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Where the skills next to `ownDir` live: the folder of a skill `<name>` is `<root>/<name>` or `<root>/<group>/<name>`. */
export function skillLayout(ownDir = SKILL_DIR): { root: string; grouped: boolean } {
  const parent = path.dirname(ownDir);
  const grand = path.dirname(parent);
  // a checkout keeps the group folder `delivery` between the skills root and the skill
  const grouped = path.basename(parent) === 'delivery' && existsSync(path.join(grand, 'shared'));
  return { root: grouped ? grand : parent, grouped };
}

/** The absolute `SKILL.md` of the skill `name` of the installation of `ownDir`; undefined when it has none. */
export function skillFile(name: string, ownDir = SKILL_DIR): string | undefined {
  const { root, grouped } = skillLayout(ownDir);
  const direct = path.join(root, name, 'SKILL.md');
  if (!grouped) return existsSync(direct) ? direct : undefined;
  for (const group of readdirSync(root, { withFileTypes: true })) {
    const file = path.join(root, group.name, name, 'SKILL.md');
    if (group.isDirectory() && existsSync(file)) return file;
  }
  return undefined;
}

/** The folders a skill folder `<name>` sits in: the root of a flat installation, each group folder of a checkout. */
export function skillFolders(ownDir = SKILL_DIR): string[] {
  const { root, grouped } = skillLayout(ownDir);
  if (!grouped) return [root];
  return readdirSync(root, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => path.join(root, entry.name))
    .sort();
}

/**
 * The lines of a brief that bind a worker to the skill `name` (and the skills it loads by name, `uses`) of this
 * installation. `command` is the input, kept as `run \`<command>\`` so the loop's `commandOf` still finds it. Throws
 * when one of the skills is missing: a worker without its skill file would search the disk.
 */
export function skillBrief(
  name: string,
  command: string,
  uses: string[],
  ownDir = SKILL_DIR,
): string[] {
  const files = [name, ...uses].map((skill) => [skill, skillFile(skill, ownDir)] as const);
  const missing = files.filter(([, file]) => !file).map(([skill]) => skill);
  if (missing.length > 0)
    throw new Error(
      `the installation of deliver (${path.dirname(ownDir)}) lacks the skill ${missing.join(', ')}: install it next to deliver, then call the step again`,
    );
  const [, own] = files[0]!;
  const folders = skillFolders(ownDir)
    .map((folder) => `\`${folder}\``)
    .join(', ');
  return [
    `Read the skill file \`${own}\` (skill \`${name}\`) and follow it as if you were asked to run \`${command}\`. Its relative paths start at its folder. Do not look for it in your skill list or wait for a slash command.`,
    `Read every skill it or a skill it follows names from this installation only: ${files
      .slice(1)
      .map(([skill, file]) => `\`${skill}\` \`${file}\``)
      .join(
        '; ',
      )}; any other skill \`<name>\` is the \`<name>/SKILL.md\` of one of ${folders}. This overrides a skill text that points at \`~/.claude/skills\`, \`.claude/skills\` or \`.agents/skills\`, and the Skill tool for these skills; never use another copy on disk.`,
  ];
}
