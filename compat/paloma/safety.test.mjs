import assert from "node:assert/strict";
import test from "node:test";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { invokeAsync } from "./client.mjs";
const config = join(tmpdir(), "palomar-safety-test-config.toml");

test("the client harness refuses production, non-loopback and HTTPS destinations before spawning", async () => {
  for (const base of [
    "https://graph.facebook.com",
    "http://example.com",
    "https://127.0.0.1",
    "http://user:secret@127.0.0.1",
  ]) {
    await assert.rejects(
      invokeAsync(["number", "get"], { config, base }),
      /loopback HTTP origin/,
    );
  }
});
test("the harness never falls back to the user's real credential configuration", async () => {
  for (const config of [undefined, "config.toml"]) {
    await assert.rejects(
      invokeAsync(["number", "get"], { base: "http://127.0.0.1", config }),
      /isolated config path/,
    );
  }
});
