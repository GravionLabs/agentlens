// `deliver.workerEnv` of .agents/config.json: environment variables every worker session gets (the loop and the
// lead pass it in `env` of `start-worker`). A name that would change the gates is refused: wrong input, exit 64.
import { UsageError } from './gates/result.mts';

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const REFUSED = /^(DELIVER_|GH_|GITHUB_)/i;

/** The validated variables, `{}` when the key is absent; anything else than an object of strings is a usage error. */
export function workerEnv(deliver: unknown): Record<string, string> {
  const value = (deliver as { workerEnv?: unknown } | undefined | null)?.workerEnv;
  if (value === undefined) return {};
  if (!value || typeof value !== 'object' || Array.isArray(value))
    throw new UsageError('deliver.workerEnv is an object of environment variables (name: string)');
  const env: Record<string, string> = {};
  for (const [name, text] of Object.entries(value)) {
    if (!NAME.test(name)) throw new UsageError(`deliver.workerEnv: "${name}" is no variable name`);
    if (REFUSED.test(name))
      throw new UsageError(
        `deliver.workerEnv: ${name} is refused (DELIVER_*, GH_* and GITHUB_* would change the gates)`,
      );
    if (typeof text !== 'string')
      throw new UsageError(`deliver.workerEnv: ${name} needs a string value`);
    env[name] = text;
  }
  return env;
}
