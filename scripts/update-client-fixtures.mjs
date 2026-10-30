// Run the actual companion client without sockets; never synthesize its request bodies.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CASES } from "../compat/paloma/cases.mjs";
import { identity, invokeAsync } from "../compat/paloma/client.mjs";
assert(
  process.argv.slice(2).every((arg) => arg === "--check"),
  "Usage: node scripts/update-client-fixtures.mjs [--check]",
);
const sourceRef = process.env.PALOMAR_PALOMA_REF ?? null;
if (sourceRef !== null)
  assert.match(
    sourceRef,
    /^[0-9a-f]{40}$/,
    "PALOMAR_PALOMA_REF must be a full source commit SHA.",
  );
const target = new URL(
  "../tests/fixtures/paloma-requests.json",
  import.meta.url,
);
const temp = mkdtempSync(join(tmpdir(), "palomar-client-fixtures-"));
try {
  const producer = identity();
  const cases = [];
  for (const { name, args } of CASES) {
    const result = await invokeAsync(args, {
      dryRun: true,
      config: join(temp, "config.toml"),
      base: "http://127.0.0.1:4590",
    });
    assert.equal(result.code, 0, `${name}: ${result.stderr}`);
    assert.equal(new URL(result.value.url).origin, "http://127.0.0.1:4590");
    cases.push({ name, args, request: result.value });
  }
  if (process.argv.includes("--check")) {
    const previous = JSON.parse(readFileSync(target, "utf8"));
    assert.equal(
      producer.version,
      previous.producer.version,
      "Explicitly review client version changes before refreshing fixtures.",
    );
    assert.deepEqual(cases, previous.cases);
    console.log(
      `${cases.length} actual Paloma request contracts match the fixtures (${producer.version}).`,
    );
  } else {
    writeFileSync(
      target,
      JSON.stringify(
        {
          producer: {
            ...producer,
            source_checkout_ref: sourceRef,
          },
          cases,
        },
        null,
        2,
      ) + "\n",
    );
    console.log(
      `Captured ${cases.length} requests from ${producer.version}; review the fixture diff before committing.`,
    );
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
