import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e-ui",
  timeout: 90_000,
  expect: { timeout: 15_000 },
  workers: 1,
  fullyParallel: false,
  retries: 0,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:7878",
    channel: "chrome",
    trace: "retain-on-failure",
  },
});
