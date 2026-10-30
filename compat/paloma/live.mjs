// Real Paloma HTTP transport + Palomar process. Requires loopback socket permissions.
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { CASES, PHONE, USER } from "./cases.mjs";
import { identity, invokeAsync } from "./client.mjs";
import { request, startServer, until, SECRET } from "./server.mjs";
import { saveReport } from "./report.mjs";

const temp = await mkdtemp(join(tmpdir(), "palomar-compatibility-"));
const captures = new Map();
const receiverErrors = [];
const receiver = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, "http://127.0.0.1");
    if (req.method === "GET") {
      assert.equal(url.searchParams.get("hub.verify_token"), "compat-verify");
      res.end(url.searchParams.get("hub.challenge"));
      return;
    }
    assert.equal(req.method, "POST");
    assert.equal(
      req.headers.authorization,
      undefined,
      "Webhooks must not leak Graph credentials.",
    );
    assert.equal(req.headers["content-type"], "application/json");
    const chunks = [];
    let size = 0;
    for await (const chunk of req) {
      size += chunk.length;
      assert(size <= 1024 * 1024);
      chunks.push(chunk);
    }
    const body = Buffer.concat(chunks).toString("utf8");
    assert.equal(
      req.headers["x-hub-signature-256"],
      `sha256=${createHmac("sha256", SECRET).update(body).digest("hex")}`,
    );
    const value = JSON.parse(body).entry[0].changes[0].value.statuses[0];
    const key = `${value.id}:${value.status}`;
    const attempts = captures.get(key) ?? [];
    attempts.push(body);
    captures.set(key, attempts);
    res.statusCode = attempts.length === 1 ? 503 : 200;
    res.end();
  } catch (error) {
    receiverErrors.push(error);
    res.statusCode = 400;
    res.end();
  }
});
let server;
let producer;
let failure;
const startedAt = new Date().toISOString();
const completed = [];
try {
  producer = identity();
  const expected = JSON.parse(
    await readFile(
      new URL("../../tests/fixtures/paloma-requests.json", import.meta.url),
      "utf8",
    ),
  );
  assert.equal(
    producer.version,
    expected.producer.version,
    "Review new client versions before changing the compatibility target.",
  );
  receiver.listen(0, "127.0.0.1");
  await once(receiver, "listening");
  server = await startServer();
  const { base } = server;
  const control = (path, body, method) => request(base, path, body, method);
  const cli = async (args, options = {}) => {
    const result = await invokeAsync(args, {
      base,
      config: join(temp, "config.toml"),
      ...options,
    });
    assert.equal(result.code, 0, result.stderr);
    return result.value;
  };
  const fail = async (args, code, detail, options = {}) => {
    const result = await invokeAsync(args, {
      base,
      config: join(temp, "config.toml"),
      ...options,
    });
    assert.equal(result.code, code, result.stderr);
    assert(result.stderr.includes(detail), result.stderr);
  };
  const args = (name) => CASES.find((item) => item.name === name).args;
  const delivered = async (id) =>
    until(
      () => control("/_palomar/conversations"),
      (value) =>
        value.data.some(
          (message) => message.id === id && message.status === "delivered",
        ),
    );
  await control("/_palomar/health");
  const callback = `http://127.0.0.1:${receiver.address().port}/callback`;
  await control(
    "/_palomar/webhook",
    {
      scope: "app",
      callback_url: callback,
      verify_token: "compat-verify",
      fields: ["messages"],
    },
    "PUT",
  );
  // This also tests Paloma's callback handshake (without blocking the receiver event loop).
  await cli([
    "webhook",
    "subscribe",
    "--callback-url",
    callback,
    "--verify-token",
    "compat-verify",
  ]);
  assert.equal((await cli(args("number-get"))).id, PHONE);
  assert.equal((await cli(args("number-list"))).data[0].id, PHONE);
  assert.equal(
    (await cli(args("profile-get"))).data[0].messaging_product,
    "whatsapp",
  );
  const text = (await cli(args("text"))).messages[0].id;
  await delivered(text);
  const journal = await until(
    () => control("/_palomar/webhooks"),
    (value) => {
      const hooks = value.data.filter(
        (hook) =>
          JSON.parse(hook.body).entry[0].changes[0].value.statuses?.[0]?.id ===
          text,
      );
      return (
        hooks.length === 2 && hooks.every((hook) => hook.status === "delivered")
      );
    },
  );
  const hooks = journal.data.filter(
    (hook) =>
      JSON.parse(hook.body).entry[0].changes[0].value.statuses?.[0]?.id ===
      text,
  );
  assert.deepEqual(
    hooks.map(
      (hook) =>
        JSON.parse(hook.body).entry[0].changes[0].value.statuses[0].status,
    ),
    ["sent", "delivered"],
  );
  for (const hook of hooks) assert.equal(hook.total_attempts, 2);
  for (const status of ["sent", "delivered"]) {
    const bodies = captures.get(`${text}:${status}`);
    assert.equal(bodies.length, 2);
    assert.equal(bodies[0], bodies[1]);
  }
  completed.push(
    "text response parsing, callback verification, status order, HMAC bytes, transient receiver retries",
  );
  await delivered((await cli(args("location"))).messages[0].id);
  completed.push("location send");
  const template = await cli(args("template-create"));
  await fail(args("template-send"), 1, "132001");
  await control(`/_palomar/templates/${template.id}/review`, {
    status: "APPROVED",
  });
  const templateId = (await cli(args("template-send"))).messages[0].id;
  const rendered = await delivered(templateId);
  assert.equal(
    rendered.data.find((message) => message.id === templateId).body,
    "Hi Ana",
  );
  completed.push(
    "template creation, pending error parsing, approved variable rendering",
  );
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
    "base64",
  );
  const file = join(temp, "sample.png");
  await writeFile(file, png);
  const media = await cli(["media", "upload", file, "--type", "image/png"]);
  assert.equal((await cli(["media", "get", media.id])).id, media.id);
  const download = join(temp, "download.png");
  await cli(["media", "download", media.id, "--out", download]);
  assert.deepEqual(await readFile(download), png);
  await delivered(
    (
      await cli([
        "send",
        "image",
        USER,
        "--id",
        media.id,
        "--caption",
        "Compatibility image",
      ])
    ).messages[0].id,
  );
  await cli(["media", "delete", media.id]);
  completed.push(
    "actual multipart upload, signed authenticated byte-for-byte download, image send/delete",
  );
  await fail(args("number-get"), 3, "190", {
    token: "invalid-compatibility-token",
  });
  await control("/_palomar/faults", { code: 131026, mode: "sync", count: 1 });
  await fail(args("text"), 1, "131026");
  await control("/_palomar/faults", { code: 131047, mode: "sync", count: 1 });
  await fail(args("text"), 6, "131047");
  completed.push("auth, Graph API and messaging-policy error exit codes");
  const owner = (
    await control("/_palomar/wabas", { name: "Paloma compatibility" })
  ).data.id;
  const phone = (
    await control("/_palomar/phone_numbers", {
      waba_id: owner,
      display_phone_number: "15559998888",
      verified_name: "Compatibility sender",
    })
  ).data.id;
  await cli(["number", "register", "--pin", "123456"], { phone, waba: owner });
  const reader = await control("/_palomar/credentials", {
    name: "Reader",
    waba_id: owner,
    access: "read_only",
  });
  assert.equal(
    (
      await cli(args("number-get"), {
        phone,
        waba: owner,
        token: reader.access_token,
      })
    ).id,
    phone,
  );
  await fail(args("number-get"), 3, "200", { token: reader.access_token });
  await fail(args("text"), 3, "200", {
    phone,
    waba: owner,
    token: reader.access_token,
  });
  const writer = await control("/_palomar/credentials", {
    name: "Writer",
    waba_id: owner,
    access: "read_write",
  });
  const ownedId = (
    await cli(args("text"), { phone, waba: owner, token: writer.access_token })
  ).messages[0].id;
  const owned = (await delivered(ownedId)).data.find(
    (message) => message.id === ownedId,
  );
  assert.equal(owned.waba_id, owner);
  assert.equal(owned.phone_number_id, phone);
  await control(`/_palomar/credentials/${writer.data.id}`, undefined, "DELETE");
  await fail(args("number-get"), 3, "190", {
    phone,
    waba: owner,
    token: writer.access_token,
  });
  completed.push(
    "second WABA, registration, scoped reads/writes, ownership isolation, revocation",
  );
  assert.deepEqual(receiverErrors, []);
} catch (error) {
  failure = error;
} finally {
  const cleanups = [
    async () => {
      if (server) await server.stop();
    },
    async () => {
      receiver.closeAllConnections();
      if (receiver.listening) {
        receiver.close();
        await once(receiver, "close");
      }
    },
    () => rm(temp, { recursive: true, force: true }),
  ];
  for (const cleanup of cleanups) {
    try {
      await cleanup();
    } catch (error) {
      failure ??= error;
    }
  }
}

const report = {
  status: failure ? "failed" : "passed",
  started_at: startedAt,
  finished_at: new Date().toISOString(),
  client: producer
    ? {
        ...producer,
        source_checkout_ref: process.env.PALOMAR_PALOMA_REF ?? null,
      }
    : null,
  graph_version: "v26.0",
  passed: completed,
  ...(failure
    ? { error: { name: failure.name, message: failure.message } }
    : {}),
};
const reportPath = await saveReport(report);
console.log(JSON.stringify(report, null, 2));
console.error(`Compatibility report saved: ${reportPath}`);
if (failure) {
  console.error(failure.stack ?? failure);
  process.exitCode = 1;
}
