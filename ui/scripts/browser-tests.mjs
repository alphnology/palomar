// Use Node's native TypeScript stripping; avoid Playwright's legacy ESM loader hooks.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const result = spawnSync(
  process.execPath,
  [
    fileURLToPath(
      new URL("../node_modules/@playwright/test/cli.js", import.meta.url),
    ),
    "test",
    ...process.argv.slice(2),
  ],
  {
    cwd: new URL("../", import.meta.url),
    stdio: "inherit",
    env: { ...process.env, PW_DISABLE_TS_ESM: "1" },
  },
);
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
