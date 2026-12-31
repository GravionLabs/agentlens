import { defineConfig, devices } from "@playwright/test";

/** `pnpm test:e2e`: the browser check of the demo, see docs/STYLEGUIDE.md ("Contrast of controls"). */
export default defineConfig({
  testDir: ".",
  testMatch: "*.e2e.ts",
  outputDir: "../tmp/e2e",
  globalSetup: "./server.ts",
  fullyParallel: true,
  forbidOnly: !!process.env["CI"],
  reporter: "list",
  timeout: 60_000,
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
});
