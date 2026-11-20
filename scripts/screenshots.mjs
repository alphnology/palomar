#!/usr/bin/env node
// Capture the README screenshots of the portal and the simulator, in light and dark.
//
// Starts a fresh Palomar (built with `--features embed-ui`) on port 4590, seeds a short
// demo conversation through the public HTTP APIs, and writes PNGs to assets/screenshots/.
// Usage: node scripts/screenshots.mjs [--bin target/debug/palomar] [--port 4590]
// The default port matches the docs, since the portal shows its base URL.
// Needs `npm ci --prefix ui` and `npx --prefix ui playwright install chromium`.

import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdir } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(path.join(root, "ui", "package.json"));
const { chromium } = require("playwright");

const args = process.argv.slice(2);
const binFlag = args.indexOf("--bin");
const bin = path.resolve(
  root,
  binFlag >= 0 ? args[binFlag + 1] : path.join("target", "debug", "palomar"),
);
const portFlag = args.indexOf("--port");
const port = portFlag >= 0 ? args[portFlag + 1] : "4590";
const outDir = path.join(root, "assets", "screenshots");

const WABA = "1000000000000101";
const PHONE = "1000000000000201";
const ANA = "15551230001";
const BEN = "15551230002";

function start() {
  const child = spawn(bin, ["--port", port], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  return new Promise((resolve, reject) => {
    let out = "";
    child.on("error", reject);
    child.on("exit", (code) =>
      reject(new Error(`palomar exited with ${code}`)),
    );
    // The startup summary prints the assigned address; read both streams for it.
    const onData = (chunk) => {
      out += chunk;
      const match = out.match(/Portal:\s+(http:\/\/[^/\s]+)\/portal/);
      if (match) resolve({ child, base: match[1] });
    };
    child.stdout.on("data", onData);
    child.stderr.on("data", onData);
  });
}

async function call(base, method, route, body, token = "EMULATOR_TOKEN") {
  const res = await fetch(base + route, {
    method,
    headers: {
      "Content-Type": "application/json",
      ...(route.startsWith("/v") && { Authorization: `Bearer ${token}` }),
    },
    body: body && JSON.stringify(body),
  });
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${route}: ${JSON.stringify(json)}`);
  return json;
}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function waitForStatus(base, id, status) {
  for (let i = 0; i < 100; i += 1) {
    const { data } = await call(base, "GET", "/_palomar/conversations");
    if (data.some((m) => m.id === id && m.status === status)) return;
    await pause(50);
  }
  throw new Error(`${id} never reached ${status}`);
}

async function send(base, to, message) {
  const sent = await call(base, "POST", `/v26.0/${PHONE}/messages`, {
    messaging_product: "whatsapp",
    to,
    ...message,
  });
  const id = sent.messages[0].id;
  await waitForStatus(base, id, "delivered");
  return id;
}

const reply = (base, waId, message) =>
  call(base, "POST", `/_palomar/sessions/${waId}/messages`, message);

// A webhook receiver that answers the verification handshake and accepts deliveries,
// so the portal's webhook journal shows real signed captures.
function receiver() {
  const server = createServer((req, res) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (req.method === "GET") {
      res.end(url.searchParams.get("hub.challenge") ?? "");
      return;
    }
    req.resume();
    req.on("end", () => res.end("ok"));
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve(server));
  });
}

async function seed(base, hook) {
  await call(base, "PUT", "/_palomar/webhook", {
    scope: "app",
    callback_url: `http://127.0.0.1:${hook.address().port}/webhook`,
    verify_token: "emulator-verify-token",
    fields: ["messages"],
  });
  await reply(base, ANA, {
    type: "text",
    text: { body: "Hi! Is my order on its way?" },
  });
  await send(base, ANA, {
    type: "text",
    text: { body: "Hi Ana! Order #4821 left the warehouse this morning 📦" },
  });
  const question = await send(base, ANA, {
    type: "interactive",
    interactive: {
      type: "button",
      body: { text: "Would you like delivery updates on WhatsApp?" },
      action: {
        buttons: [
          { type: "reply", reply: { id: "updates_yes", title: "Yes, please" } },
          { type: "reply", reply: { id: "updates_no", title: "No, thanks" } },
        ],
      },
    },
  });
  await reply(base, ANA, {
    type: "interactive",
    interactive: {
      type: "button_reply",
      button_reply: { id: "updates_yes", title: "Yes, please" },
    },
    context: { message_id: question },
  });
  await send(base, ANA, {
    type: "text",
    text: { body: "Done. We'll message you when it arrives." },
  });
  await call(base, "POST", `/_palomar/sessions/${ANA}/read`);
  await reply(base, BEN, {
    type: "text",
    text: { body: "Do you deliver on Sundays?" },
  });
  await send(base, BEN, {
    type: "text",
    text: { body: "We do, between 10:00 and 16:00. Want me to book a slot?" },
  });
}

async function capture(base) {
  await mkdir(outDir, { recursive: true });
  const browser = await chromium.launch(
    process.env.PALOMAR_BROWSER_PATH
      ? { executablePath: process.env.PALOMAR_BROWSER_PATH }
      : {},
  );
  const shots = [
    { name: "portal", url: `/portal/wabas/${WABA}/overview` },
    { name: "simulator", url: "/simulator" },
  ];
  try {
    for (const scheme of ["light", "dark"]) {
      const page = await browser.newPage({
        viewport: { width: 1440, height: 900 },
        deviceScaleFactor: 2,
        colorScheme: scheme,
      });
      for (const shot of shots) {
        // The live event stream never idles, so wait for load and then let it render.
        await page.goto(base + shot.url, { waitUntil: "load" });
        await pause(1500);
        const file = path.join(outDir, `${shot.name}-${scheme}.png`);
        await page.screenshot({ path: file });
        console.log(path.relative(root, file));
      }
      await page.close();
    }
  } finally {
    await browser.close();
  }
}

const { child, base } = await start();
const hook = await receiver();
try {
  await seed(base, hook);
  await capture(base);
} finally {
  child.removeAllListeners("exit");
  child.kill("SIGTERM");
  hook.close();
}
