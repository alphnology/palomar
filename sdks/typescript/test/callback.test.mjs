import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { createHmac, randomUUID } from "node:crypto";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Client, Server } from "../dist/index.js";

const binary = process.env.PALOMAR_TEST_BINARY
  ? resolve(process.env.PALOMAR_TEST_BINARY)
  : fileURLToPath(new URL("../../../target/debug/palomar", import.meta.url));

test("a real bot verifies signed inbound delivery and replies with explicit test credentials", async (t) => {
  const token = randomUUID(),
    appSecret = randomUUID();
  const owned = await Server.start(binary, { token, appSecret });
  t.after(() => owned.stop());
  const bot = new Client(owned.client.baseUrl, { token });
  const errors = [];
  const receiver = createServer(async (request, response) => {
    try {
      if (request.method === "GET") {
        response.end(
          new URL(request.url, "http://localhost").searchParams.get(
            "hub.challenge",
          ),
        );
        return;
      }
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const raw = Buffer.concat(chunks);
      assert.equal(
        request.headers["x-hub-signature-256"],
        `sha256=${createHmac("sha256", appSecret).update(raw).digest("hex")}`,
      );
      const message = JSON.parse(raw.toString()).entry[0].changes[0].value
        .messages?.[0];
      if (message?.text?.body === "Signed customer request") {
        await bot.request("POST", "/v26.0/1000000000000201/messages", {
          messaging_product: "whatsapp",
          to: message.from,
          type: "text",
          text: { body: "Signed bot reply" },
        });
      }
      response.end("ok");
    } catch (error) {
      errors.push(error);
      response.writeHead(500);
      response.end();
    }
  });
  await new Promise((accept) => receiver.listen(0, "127.0.0.1", accept));
  t.after(() => {
    receiver.closeAllConnections();
    return new Promise((accept) => receiver.close(accept));
  });
  await owned.client.request("PUT", "/_palomar/webhook", {
    scope: "app",
    callback_url: `http://127.0.0.1:${receiver.address().port}/callback`,
    verify_token: "synthetic-only",
    fields: ["messages"],
  });
  await owned.client.inbound("15551230001", {
    text: { body: "Signed customer request" },
  });
  const reply = await owned.client.waitForMessage(
    (message) =>
      message.direction === "outbound" && message.body === "Signed bot reply",
  );
  await owned.client.waitForStatus(reply.id, "delivered");
  await owned.client.waitForWebhook(
    (capture) =>
      capture.status === "delivered" &&
      JSON.parse(capture.body).entry[0].changes[0].value.messages?.[0]?.text
        ?.body === "Signed customer request",
  );
  assert.deepEqual(errors, []);
});
