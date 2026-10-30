import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  WebhookJournal,
  captureSummary,
  curlCommand,
  headerText,
} from "./WebhookJournal";
import { snapshot } from "../../test/fixtures";
import type { Webhook } from "../../lib/protocol/types";

const hook = (id: string, value: unknown, field = "messages"): Webhook =>
  ({
    id,
    waba_id: "1000000000000101",
    timestamp: "1700000000",
    body: JSON.stringify({
      object: "whatsapp_business_account",
      entry: [{ id: "1000000000000101", changes: [{ field, value }] }],
    }),
    headers: { "X-Hub-Signature-256": "sha256=abc" },
    status: "delivered",
    endpoint: "http://127.0.0.1:3000/webhook",
    attempts: [],
    total_attempts: 1,
  }) as Webhook;

const status = hook("webhook.1", {
  statuses: [{ status: "delivered", recipient_id: "15551230001" }],
});
const inbound = hook("webhook.2", {
  messages: [{ type: "text", from: "15551230001" }],
});
const template = hook(
  "webhook.3",
  { event: "APPROVED", message_template_name: "order_update" },
  "message_template_status_update",
);

it("summarizes captures by field and event", () => {
  expect(captureSummary(status)).toEqual({
    field: "messages",
    summary: "Status delivered · to 15551230001",
  });
  expect(captureSummary(inbound).summary).toBe(
    "Inbound text · from 15551230001",
  );
  expect(captureSummary(template)).toEqual({
    field: "message_template_status_update",
    summary: "APPROVED · order_update",
  });
});

it("builds a curl command that replays the exact signed bytes", () => {
  const command = curlCommand(hook("webhook.4", { note: "it's" }));
  expect(command).toContain("curl -X POST 'http://127.0.0.1:3000/webhook'");
  expect(command).toContain("-H 'X-Hub-Signature-256: sha256=abc'");
  expect(command).toContain(`it'\\''s`);
  const orphan = { ...hook("webhook.5", {}), endpoint: null };
  expect(curlCommand(orphan)).toContain("curl -X POST '<YOUR_RECEIVER_URL>'");
});

it("lists summaries, filters by field, and formats the payload by default", () => {
  const html = renderToStaticMarkup(
    createElement(WebhookJournal, {
      state: {
        ...snapshot,
        data: { ...snapshot.data, webhooks: [status, inbound, template] },
      },
      connected: true,
    }),
  );
  expect(html).toContain("Status delivered · to 15551230001");
  expect(html).toContain("All fields");
  expect(html).toContain("Copy as curl");
  expect(html).toContain("Show the exact signed bytes");
  expect(html).toContain(
    "&quot;object&quot;: &quot;whatsapp_business_account&quot;",
  );
});

it("copies headers in the same form the inspector shows", () => {
  const text = headerText(hook("webhook.6", {}));
  expect(text).toContain("X-Hub-Signature-256: sha256=abc");
  expect(text.split("\n").every((line) => line.includes(": "))).toBe(true);
});
