// Replaces `core/backend.ts` in the `demo` build configuration.
import type { Ipc } from "../core/ipc";
import { DemoIpc } from "./demo-ipc";

export const IPC_FACTORY = (): Ipc => new DemoIpc();

/** The demo and its screenshots show the same times wherever they run. */
export const FIXED_ZONE: string | null = "UTC";
