import { defineConfig } from "@playwright/test";

// Browser UI checks serve the built app through request interception, without a dev server.
export default defineConfig({
  testDir: "./browser",
  fullyParallel: true,
  retries: process.env.CI ? 1 : 0,
  reporter: [["list"], ["html", { open: "never" }]],
  use: {
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    baseURL: "http://palomar.test",
    viewport: { width: 1440, height: 1100 },
    launchOptions: process.env.PALOMAR_BROWSER_PATH
      ? { executablePath: process.env.PALOMAR_BROWSER_PATH }
      : {},
  },
});
