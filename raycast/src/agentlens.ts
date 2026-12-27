import { getPreferenceValues } from "@raycast/api";
import { execFile } from "node:child_process";
import { constants } from "node:fs";
import { access, stat } from "node:fs/promises";
import { homedir } from "node:os";
import path from "node:path";
import type { Reports } from "./types";

/** The layout of the reports this extension reads (`report::SCHEMA_VERSION` of the core). */
export const SCHEMA_VERSION = 2;
export const DEFAULT_TIMEOUT_MS = 60_000;
export const RELEASE_URL = "https://github.com/GravionLabs/agentlens/releases/latest";
export const DOWNLOAD_URL = "https://gravionlabs.github.io/agentlens/guide/download";

/** A report of many sessions is a few MB; the default of Node (1 MB) would cut it off. */
const MAX_OUTPUT_BYTES = 256 * 1024 * 1024;

export type AgentlensErrorKind =
  /** There is no `agentlens` where it was looked for. */
  | "not-found"
  /** It could not be started or ended with an exit code other than 0. */
  | "failed"
  | "timeout"
  /** The output is not the JSON envelope. */
  | "invalid-output"
  /** AgentLens is older than this extension. */
  | "agentlens-outdated"
  /** AgentLens is newer than this extension. */
  | "extension-outdated";

export class AgentlensError extends Error {
  override readonly name = "AgentlensError";

  constructor(
    readonly kind: AgentlensErrorKind,
    message: string,
    /** What `agentlens` wrote to stderr. */
    readonly stderr = "",
  ) {
    super(message);
  }
}

/** What the lookup of the binary reads from the machine. */
export interface System {
  platform: NodeJS.Platform;
  env: Record<string, string | undefined>;
  home: string;
  isExecutable(file: string): Promise<boolean>;
}

/**
 * The path of `agentlens`: the preference, then `PATH`, then the places the installers use.
 * A graphical program on macOS does not get the `PATH` of the shell, hence the last step.
 * A preference that names no program is an error: another binary could show other numbers.
 */
export async function resolveBinary(
  preference: string | undefined,
  system: System = localSystem(),
): Promise<string> {
  const { platform, env, home, isExecutable } = system;
  const windows = platform === "win32";
  const paths = windows ? path.win32 : path.posix;

  const chosen = preference?.trim();
  if (chosen) {
    const file = /^~[/\\]/.test(chosen) ? paths.join(home, chosen.slice(2)) : chosen;
    if (await isExecutable(file)) return file;
    throw new AgentlensError(
      "not-found",
      `The AgentLens path in the extension preferences is not a program: ${file}`,
    );
  }

  const name = windows ? "agentlens.exe" : "agentlens";
  const onPath = (env.PATH ?? "")
    .split(paths.delimiter)
    .filter((dir) => paths.isAbsolute(dir))
    .map((dir) => paths.join(dir, name));
  const installed = installDirs(system).map((dir) => paths.join(dir, name));
  for (const file of [...onPath, ...installed]) {
    if (await isExecutable(file)) return file;
  }
  throw new AgentlensError(
    "not-found",
    `agentlens was not found on PATH or at ${installed.join(", ")}. Install AgentLens, or set the path in the extension preferences.`,
  );
}

/** Where the installers put the command line tools (docs/guide/download.md). */
function installDirs({ platform, env, home }: System): string[] {
  if (platform === "win32") {
    const local = env.LOCALAPPDATA ?? path.win32.join(home, "AppData", "Local");
    return [path.win32.join(local, "AgentLens")];
  }
  const links = path.posix.join(home, ".local", "bin");
  return platform === "linux" ? [links, "/usr/bin"] : [links];
}

function localSystem(): System {
  return { platform: process.platform, env: process.env, home: homedir(), isExecutable };
}

async function isExecutable(file: string): Promise<boolean> {
  try {
    await access(file, constants.X_OK);
    return (await stat(file)).isFile();
  } catch {
    return false;
  }
}

export type ProcessResult =
  /** `exitCode` is null when a signal ended the process. */
  | { status: "exited"; exitCode: number | null; stdout: string; stderr: string }
  | { status: "timeout"; stderr: string }
  /** The process could not be started, or its output could not be read. */
  | { status: "error"; code: string; message: string };

export type ProcessRunner = (
  file: string,
  args: string[],
  timeoutMs: number,
) => Promise<ProcessResult>;

/** Runs a program without a shell. */
export const runProcess: ProcessRunner = (file, args, timeoutMs) =>
  new Promise((resolve) => {
    execFile(
      file,
      args,
      {
        timeout: timeoutMs,
        killSignal: "SIGKILL",
        maxBuffer: MAX_OUTPUT_BYTES,
        windowsHide: true,
      },
      (error, stdout, stderr) => {
        if (!error) resolve({ status: "exited", exitCode: 0, stdout, stderr });
        else if (typeof error.code === "string")
          resolve({ status: "error", code: error.code, message: error.message });
        else if (error.killed) resolve({ status: "timeout", stderr });
        else resolve({ status: "exited", exitCode: error.code ?? null, stdout, stderr });
      },
    );
  });

export interface RunOptions {
  timeoutMs?: number;
  /** For tests: the process runner and the machine the binary is looked up on. */
  run?: ProcessRunner;
  system?: System;
}

/**
 * Runs `agentlens <args> --format json --envelope` and returns its report.
 * Every failure is an `AgentlensError`.
 */
export async function runAgentlens<Command extends keyof Reports>(
  args: readonly [Command, ...string[]],
  { timeoutMs = DEFAULT_TIMEOUT_MS, run = runProcess, system }: RunOptions = {},
): Promise<Reports[Command]> {
  const { agentlensPath } = getPreferenceValues<{ agentlensPath?: string }>();
  const binary = await resolveBinary(agentlensPath, system);
  const result = await run(binary, [...args, "--format", "json", "--envelope"], timeoutMs);

  if (result.status === "timeout") {
    throw new AgentlensError(
      "timeout",
      `agentlens ${args[0]} did not finish within ${timeoutMs / 1000} s.`,
      result.stderr,
    );
  }
  if (result.status === "error") {
    // The file can disappear between the lookup and the start.
    if (result.code === "ENOENT") {
      throw new AgentlensError("not-found", `${binary} was not found.`);
    }
    throw new AgentlensError("failed", `${binary} could not be run: ${result.message}`);
  }
  if (result.exitCode !== 0) {
    if (/unexpected argument '--envelope'/.test(result.stderr)) {
      throw new AgentlensError(
        "agentlens-outdated",
        "Please update AgentLens: the installed release is too old for this extension.",
        result.stderr,
      );
    }
    const end =
      result.exitCode === null ? "was ended by a signal" : `exited with code ${result.exitCode}`;
    throw new AgentlensError("failed", `agentlens ${args[0]} ${end}.`, result.stderr);
  }
  return readEnvelope(result.stdout) as Reports[Command];
}

/** The `data` of the envelope `{ schema_version, data }`, when its version is the one we read. */
export function readEnvelope(output: string): unknown {
  let envelope: unknown;
  try {
    envelope = JSON.parse(output);
  } catch {
    throw new AgentlensError("invalid-output", "The output of agentlens is not JSON.");
  }
  if (
    typeof envelope !== "object" ||
    envelope === null ||
    !("schema_version" in envelope) ||
    typeof envelope.schema_version !== "number" ||
    !("data" in envelope)
  ) {
    throw new AgentlensError(
      "invalid-output",
      "The output of agentlens has no schema version, so it cannot be read safely.",
    );
  }
  const version = envelope.schema_version;
  if (version > SCHEMA_VERSION) {
    throw new AgentlensError(
      "extension-outdated",
      `Please update the extension: AgentLens prints schema version ${version}, this extension reads version ${SCHEMA_VERSION}.`,
    );
  }
  if (version < SCHEMA_VERSION) {
    throw new AgentlensError(
      "agentlens-outdated",
      `Please update AgentLens: it prints schema version ${version}, this extension reads version ${SCHEMA_VERSION}.`,
    );
  }
  return envelope.data;
}

const TITLES: Record<AgentlensErrorKind, string> = {
  "not-found": "AgentLens not found",
  failed: "AgentLens failed",
  timeout: "AgentLens took too long",
  "invalid-output": "Unexpected output from AgentLens",
  "agentlens-outdated": "Please update AgentLens",
  "extension-outdated": "Please update the extension",
};

/** The texts of the shared error view, for every surface that shows an error. */
export function describeError(error: unknown): { title: string; message: string; stderr: string } {
  if (error instanceof AgentlensError) {
    return { title: TITLES[error.kind], message: error.message, stderr: error.stderr.trim() };
  }
  const message = error instanceof Error ? error.message : String(error);
  return { title: TITLES.failed, message, stderr: "" };
}

/** The shared error view as Markdown. */
export function errorMarkdown(error: unknown): string {
  const { title, message, stderr } = describeError(error);
  // Indented, not fenced: stderr could hold a fence of its own.
  const output = stderr ? [stderr.replace(/^/gm, "    ")] : [];
  return [
    `# ${title}`,
    message,
    ...output,
    `[Latest release](${RELEASE_URL}) · [Download page](${DOWNLOAD_URL})`,
  ].join("\n\n");
}
