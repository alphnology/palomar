import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  WebhookJournal,
  captureSummary,
  curlCommand,
  headerText,
} from "./WebhookJournal";
import { MissingSubscriptionNotice } from "./CallbackSettings";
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

it("summarizes call events and call permission replies", () => {
  const call = (value: unknown) =>
    hook("webhook.c", { calls: [value] }, "calls");
  expect(
    captureSummary(
      call({ event: "connect", direction: "USER_INITIATED", from: "155501" }),
    ).summary,
  ).toBe("Call connect · from 155501");
  expect(
    captureSummary(
      call({
        event: "terminate",
        direction: "BUSINESS_INITIATED",
        to: "155501",
        duration: 30,
      }),
    ).summary,
  ).toBe("Call terminate · to 155501 · 30 s");
  expect(
    captureSummary(
      call({ event: "terminate", direction: "USER_INITIATED", from: "155501" }),
    ).summary,
  ).toBe("Call terminate · from 155501 · not answered");
  expect(
    captureSummary(
      hook(
        "webhook.s",
        {
          statuses: [
            { type: "call", status: "RINGING", recipient_id: "155501" },
          ],
        },
        "calls",
      ),
    ).summary,
  ).toBe("Call RINGING · to 155501");
  expect(
    captureSummary(
      hook("webhook.p", {
        messages: [
          {
            type: "interactive",
            from: "155501",
            interactive: {
              type: "call_permission_reply",
              call_permission_reply: {
                response: "reject",
                response_source: "automatic",
              },
            },
          },
        ],
      }),
    ).summary,
  ).toBe("Call permission reject · automatic · from 155501");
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

it("names the subscription a held capture lacks with a link to the setup steps", () => {
  const notice = (missing: { waba: boolean; field?: string }) =>
    renderToStaticMarkup(createElement(MissingSubscriptionNotice, { missing }));
  const both = notice({ waba: true, field: "messages" });
  expect(both).toContain("the WABA has not subscribed the app");
  expect(both).toContain("the app is not subscribed to the messages field");
  expect(both).toContain("docs/webhooks.md#webhook-delivery");
  const field = notice({ waba: false, field: "messages" });
  expect(field).not.toContain("the WABA has not subscribed");
  expect(field).toContain("messages field");
  expect(notice({ waba: true })).not.toContain("field (POST");
});

it("labels dropped local scenarios separately from signed payloads", () => {
  const dropped: Webhook = {
    ...inbound,
    status: "dropped",
    scenario: {
      seed: 42,
      sequence: 1,
      copies: 0,
      delay_ms: 25,
      dropped: true,
    },
    attempts: [],
    total_attempts: 0,
  };
  const html = renderToStaticMarkup(
    createElement(WebhookJournal, {
      state: { ...snapshot, data: { ...snapshot.data, webhooks: [dropped] } },
      connected: true,
    }),
  );
  expect(html).toContain("Local scenario");
  expect(html).toContain("dropped");
  expect(html).toContain("seed 42");
});
