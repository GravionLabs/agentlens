import { HttpIpc, type Ipc, SampleIpc, TauriIpc, devBackend, runsInTauri } from "./ipc";

/** The zone this build pins times and days to; null leaves it to the setting. */
export const FIXED_ZONE: string | null = null;

/**
 * The backend the application talks to. The `demo` build configuration replaces this file with
 * `../demo/backend.ts` (`fileReplacements` in `angular.json`), so no demo code is in other builds.
 */
export const IPC_FACTORY = (): Ipc => {
  const backend = devBackend();
  if (backend) return new HttpIpc(backend);
  return runsInTauri() ? new TauriIpc() : new SampleIpc();
};
