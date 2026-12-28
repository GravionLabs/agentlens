import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import type { ProcessResult } from "./agentlens";
import { lookupProject, lookupProjects } from "./projects";

vi.mock("@raycast/api", () => ({ getPreferenceValues: () => ({}) }));

let dir: string;
beforeAll(async () => {
  dir = await mkdtemp(path.join(tmpdir(), "agentlens-raycast-"));
});
afterAll(async () => {
  await rm(dir, { recursive: true });
});

const answering = (result: ProcessResult) => vi.fn(async () => result);
const exited = (exitCode: number, stdout: string): ProcessResult => ({
  status: "exited",
  exitCode,
  stdout,
  stderr: "",
});

describe("lookupProject", () => {
  it("asks git for the remote of an existing folder", async () => {
    const run = answering(exited(0, "git@github.com:acme/demo.git\n"));
    expect(await lookupProject(dir, run)).toEqual({
      exists: true,
      remote: "git@github.com:acme/demo.git",
    });
    expect(run).toHaveBeenCalledWith(
      "git",
      ["-C", dir, "remote", "get-url", "origin"],
      expect.any(Number),
    );
  });

  it.each<[string, ProcessResult]>([
    ["no remote", exited(2, "")],
    ["no git", { status: "error", code: "ENOENT", message: "spawn git ENOENT" }],
    ["a git that hangs", { status: "timeout", stderr: "" }],
  ])("has no remote with %s", async (_name, result) => {
    expect(await lookupProject(dir, answering(result))).toEqual({ exists: true });
  });

  it("does not run git for a folder that is gone or a relative path", async () => {
    const run = vi.fn();
    expect(await lookupProject(path.join(dir, "gone"), run)).toEqual({ exists: false });
    expect(await lookupProject(".", run)).toEqual({ exists: false });
    expect(run).not.toHaveBeenCalled();
  });

  it("looks up each project", async () => {
    const gone = path.join(dir, "gone");
    expect(await lookupProjects([gone])).toEqual(new Map([[gone, { exists: false }]]));
  });
});
