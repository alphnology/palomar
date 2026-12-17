import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { mkdtemp, writeFile, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Client, ControlError, Server } from "../dist/index.js";

const binary = process.env.PALOMAR_TEST_BINARY
  ? resolve(process.env.PALOMAR_TEST_BINARY)
  : fileURLToPath(new URL("../../../target/debug/palomar", import.meta.url));

test("refuses remote, credential-bearing and non-origin destinations", async () => {
  for (const url of [
    "https://graph.facebook.com",
    "http://localhost:4590",
    "http://example.com",
    "http://127.0.0.1/a",
    "http://user:secret@127.0.0.1",
    "http://127.0.0.1?token=secret",
    "http://127.0.0.1:0",
  ]) {
    assert.throws(() => new Client(url));
  }
  const client = new Client("http://127.0.0.1:1");
  for (const path of [
    "https://example.com",
    "//example.com",
    "/other",
    "/_palomar/../health",
    "/_palomar/%2e%2e/health",
    "/_palomar/state#ignored",
  ]) {
    await assert.rejects(client.request("GET", path), ControlError);
  }
});

test("request deadlines, protocol failures and HTTP errors avoid raw payloads", async (t) => {
  let mode = "error";
  const http = createServer((_request, response) => {
    if (mode === "hang") return;
    if (mode === "shape") {
      response.end('{"data":[{"id":"only-an-id"}]}');
      return;
    }
    response.writeHead(401);
    response.end("private-token private-query private-body");
  });
  await new Promise((accept) => http.listen(0, "127.0.0.1", accept));
  t.after(() => {
    http.closeAllConnections();
    return new Promise((accept) => http.close(accept));
  });
  const client = new Client(`http://127.0.0.1:${http.address().port}`, {
    token: "private-token",
  });
  await assert.rejects(
    client.request("GET", "/health"),
    (error) => error.status === 401 && !String(error).includes("private-"),
  );
  assert.ok(!JSON.stringify(client).includes("private-token"));
  mode = "shape";
  await assert.rejects(client.messages(), /response shape/);
  mode = "hang";
  await assert.rejects(
    client.request("GET", "/health", undefined, { timeoutMs: 30 }),
    /deadline/,
  );
});

test("real owned lifecycle supports a bot round-trip, consumption and explicit reset", async (t) => {
  const server = await Server.start(binary);
  t.after(() => server.stop());
  const client = server.client;
  await client.inbound("15551230001", { text: { body: "Customer asks" } });
  const inbound = await client.waitForMessage(
    (message) =>
      message.direction === "inbound" && message.body === "Customer asks",
  );
  assert.equal(inbound.status, "delivered");
  const accepted = await client.request(
    "POST",
    "/v26.0/1000000000000201/messages",
    {
      messaging_product: "whatsapp",
      to: "15551230001",
      type: "text",
      text: { body: "Bot replies" },
    },
  );
  const delivered = await client.waitForStatus(
    accepted.messages[0].id,
    "delivered",
  );
  assert.equal(delivered.body, "Bot replies");
  const capture = await client.waitForWebhook(
    (capture) =>
      JSON.parse(capture.body).entry[0].changes[0].value.messages?.[0]?.text
        ?.body === "Customer asks",
  );
  assert.equal(capture.status, "no_endpoint");
  await assert.rejects(
    client.waitForMessage((message) => message.id === inbound.id, {
      timeoutMs: 80,
      pollMs: 5,
    }),
    /deadline/,
  );
  const abort = new AbortController();
  abort.abort();
  await assert.rejects(
    client.waitForMessage(() => true, { signal: abort.signal }),
  );
  const report = await client.diagnostics();
  assert.equal(report.callback_reachability, "unknown");
  await client.reset();
  assert.deepEqual(await client.messages(), []);
  await server.stop();
  await server.stop();
});

test("parallel instances do not share state and attach never resets a server", async (t) => {
  const first = await Server.start(binary);
  t.after(() => first.stop());
  const second = await Server.start(binary);
  t.after(() => second.stop());
  assert.notEqual(first.client.baseUrl, second.client.baseUrl);
  await first.client.inbound("15551230001", { text: { body: "Only first" } });
  assert.equal((await first.client.messages()).length, 1);
  assert.deepEqual(await second.client.messages(), []);
  // An attach client cannot authenticate strict Graph calls without an explicit
  // token; read-only local controls still have their usual admin semantics.
  const attached = new Client(first.client.baseUrl);
  assert.equal((await attached.messages()).length, 1);
  await second.client.reset();
  assert.equal((await attached.messages()).length, 1);
});

test("startup failures and unready children are cleaned up", async (t) => {
  await assert.rejects(
    Server.start("/does-not-exist/palomar"),
    /startup deadline/,
  );
  const folder = await mkdtemp(join(tmpdir(), "palomar-unready-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const fake = join(folder, "unready");
  const pidfile = join(folder, "pid");
  await writeFile(
    fake,
    `#!/usr/bin/env node\nrequire('node:fs').writeFileSync(${JSON.stringify(pidfile)},String(process.pid));setInterval(()=>{},1000);\n`,
    { mode: 0o700 },
  );
  await assert.rejects(
    Server.start(fake, { startupTimeoutMs: 200 }),
    /startup deadline/,
  );
  const pid = Number(await readFile(pidfile, "utf8"));
  assert.throws(() => process.kill(pid, 0), { code: "ESRCH" });
});

test("owned manual time advances domain work without wall-clock waits", async () => {
  const owned = await Server.start(binary, {
    manualTime: true,
    timeOriginSeconds: 1000,
  });
  try {
    const client = owned.client;
    const initial = await client.request("GET", "/_palomar/time");
    assert.equal(initial.wall_seconds, 1000);
    await client.request("POST", "/v26.0/1000000000000201/messages", {
      messaging_product: "whatsapp",
      to: "15551230001",
      type: "text",
      text: { body: "manual" },
    });
    const drained = await client.request("POST", "/_palomar/time/drain", {});
    assert.equal(drained.completed, true);
    assert.equal((await client.messages())[0].status, "delivered");
    assert.equal(drained.elapsed_ms, 200);
  } finally {
    await owned.stop();
  }
  await assert.rejects(
    Server.start(binary, { timeOriginSeconds: 1000 }),
    ControlError,
  );
});
