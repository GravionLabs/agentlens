// What the actions of a session need to know about its project folder on this machine.

import { stat } from "node:fs/promises";
import path from "node:path";
import { type ProcessRunner, runProcess } from "./agentlens";

const GIT_TIMEOUT_MS = 5_000;

export interface Project {
  /** The folder exists. */
  exists: boolean;
  /** The URL of the remote `origin`, when the folder is a git repository that has one. */
  remote?: string;
}

export async function lookupProject(
  project: string,
  run: ProcessRunner = runProcess,
): Promise<Project> {
  // A relative path would be read from the folder of the extension.
  if (!path.isAbsolute(project)) return { exists: false };
  const exists = await stat(project).then(
    (entry) => entry.isDirectory(),
    () => false,
  );
  if (!exists) return { exists };
  const result = await run("git", ["-C", project, "remote", "get-url", "origin"], GIT_TIMEOUT_MS);
  if (result.status !== "exited" || result.exitCode !== 0) return { exists };
  return { exists, remote: result.stdout.trim() };
}

export async function lookupProjects(projects: string[]): Promise<Map<string, Project>> {
  const found = projects.map(async (project) => [project, await lookupProject(project)] as const);
  return new Map(await Promise.all(found));
}
