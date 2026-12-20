// Replaces `core/backend.ts` in the `demo` build configuration.
import type { Ipc } from "../core/ipc";
import { DemoIpc } from "./demo-ipc";

export const IPC_FACTORY = (): Ipc => new DemoIpc();
