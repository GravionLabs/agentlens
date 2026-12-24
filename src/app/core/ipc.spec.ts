import { describe, expect, it } from "vitest";
import { SampleIpc } from "./ipc";
import resources from "./samples/resources.json";

describe("SampleIpc", () => {
  it("answers the resources command with its sample", async () => {
    await expect(new SampleIpc().invoke("resources")).resolves.toEqual(resources);
  });
});
