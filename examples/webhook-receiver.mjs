// A local receiver for verification and signed delivery; no third-party dependencies.
import { createServer } from "node:http";
import { createHmac, timingSafeEqual } from "node:crypto";

const verifyToken = process.env.WEBHOOK_VERIFY_TOKEN ?? "emulator-verify-token";
const appSecret = process.env.PALOMAR_APP_SECRET ?? "emulator-app-secret";
const port = Number(process.env.RECEIVER_PORT ?? 3000);
if (!Number.isInteger(port) || port < 1 || port > 65535)
  throw new Error("RECEIVER_PORT must be an integer from 1 to 65535.");

const server = createServer(async (request, response) => {
  const url = new URL(request.url ?? "/", "http://127.0.0.1");
  if (url.pathname !== "/webhook") {
    response.writeHead(404).end();
    return;
  }
  if (request.method === "GET") {
    const token = Buffer.from(url.searchParams.get("hub.verify_token") ?? "");
    const expected = Buffer.from(verifyToken);
    const challenge = url.searchParams.get("hub.challenge");
    if (
      url.searchParams.get("hub.mode") !== "subscribe" ||
      token.length !== expected.length ||
      !timingSafeEqual(token, expected) ||
      challenge === null
    ) {
      response.writeHead(403).end();
      return;
    }
    response.writeHead(200, { "Content-Type": "text/plain" }).end(challenge);
    return;
  }
  if (request.method !== "POST") {
    response.writeHead(405, { Allow: "GET, POST" }).end();
    return;
  }
  try {
    const chunks = [];
    let size = 0;
    for await (const chunk of request) {
      size += chunk.length;
      if (size > 1024 * 1024) {
        response.writeHead(413).end();
        return;
      }
      chunks.push(chunk);
    }
    const body = Buffer.concat(chunks);
    const header = request.headers["x-hub-signature-256"];
    if (typeof header !== "string" || !/^sha256=[a-f0-9]{64}$/.test(header)) {
      response.writeHead(401).end();
      return;
    }
    const signature = Buffer.from(header.slice(7), "hex");
    const expected = createHmac("sha256", appSecret).update(body).digest();
    if (!timingSafeEqual(signature, expected)) {
      response.writeHead(401).end();
      return;
    }
    const payload = JSON.parse(body.toString("utf8"));
    response.writeHead(200).end("ok");
    console.log(JSON.stringify(payload, null, 2));
  } catch {
    if (!response.headersSent) response.writeHead(400).end();
  }
});
server.on("error", (error) => {
  console.error(error.message);
  process.exitCode = 1;
});
server.listen(port, "127.0.0.1", () =>
  console.error(`Webhook receiver: http://127.0.0.1:${port}/webhook`),
);
for (const signal of ["SIGINT", "SIGTERM"])
  process.on(signal, () => server.close());
