import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { saveReport } from "./report.mjs";

test("saved run results replace stale success with failure and leave no partial files", async () => {
  const root = await mkdtemp(join(tmpdir(), "palomar-report-"));
  const path = join(root, "reports", "result.json");
  try {
    for (const report of [
      { status: "passed", passed: ["text", "media"] },
      {
        status: "failed",
        passed: ["text"],
        error: { message: "Receiver unavailable" },
      },
    ]) {
      assert.equal(await saveReport(report, path), path);
      assert.deepEqual(JSON.parse(await readFile(path, "utf8")), report);
      assert.deepEqual(await readdir(join(root, "reports")), ["result.json"]);
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
