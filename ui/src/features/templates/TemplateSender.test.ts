import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  TemplateSender,
  templateSendPayload,
  variableCount,
} from "./TemplateSender";
import { Simulator } from "../../app";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";
import type { Message, Template } from "../../protocol";

const template: Template = {
  waba_id: "1000000000000101",
  id: "2000000000000001",
  name: "order_update",
  language: "en_US",
  category: "UTILITY",
  status: "APPROVED",
  rejected_reason: null,
  components: [
    {
      type: "HEADER",
      format: "TEXT",
      text: "Hello {{1}}",
      example: { header_text: ["Ana"] },
    },
    {
      type: "BODY",
      text: "Order {{2}} for {{1}}. Again {{1}}.",
      example: { body_text: [["Ana", "42"]] },
    },
  ],
};
const message: Message = {
  id: "wamid.template.1",
  phone_number_id: "1000000000000201",
  wa_id: "15551230001",
  direction: "outbound",
  body: "Hi <script> {{2}}",
  template: {
    id: template.id,
    name: template.name,
    language: template.language,
    category: template.category,
    header: "<Hello>",
    footer: "<Footer>",
  },
  status: "delivered",
  timestamp: "1700000000",
  callback_data: null,
  reply_to: null,
  error: null,
};

it("builds Paloma-compatible body parameters and optional header parameters", () => {
  expect(variableCount("{{2}} {{1}} {{1}}")).toBe(2);
  expect(
    templateSendPayload(template, "15551230001", ["Ana"], ["Ana", "42"]),
  ).toEqual({
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to: "15551230001",
    type: "template",
    template: {
      name: "order_update",
      language: { code: "en_US" },
      components: [
        { type: "header", parameters: [{ type: "text", text: "Ana" }] },
        {
          type: "body",
          parameters: [
            { type: "text", text: "Ana" },
            { type: "text", text: "42" },
          ],
        },
      ],
    },
  });
  expect(
    templateSendPayload(template, "15551230001", [], []).template,
  ).not.toHaveProperty("components");
});

it("offers approved templates only and disables sending while disconnected", () => {
  const pending = {
    ...template,
    id: "pending",
    name: "not_approved",
    status: "PENDING" as const,
  };
  const state = {
    ...snapshot,
    data: { ...snapshot.data, templates: { [template.id]: template, pending } },
  };
  const html = renderToStaticMarkup(
    createElement(TemplateSender, {
      state,
      disabled: true,
      run: async () => true,
    }),
  );
  expect(html).toContain("order_update");
  expect(html).not.toContain("not_approved");
  expect(html).toMatch(
    /<details class="disclosure" open="">\s*<summary>Send an approved template/,
  );
  for (const label of [
    "Header variable 1",
    "Body variable 1",
    "Body variable 2",
    "Send template message",
    "disabled",
  ])
    expect(html).toContain(label);
  const empty = renderToStaticMarkup(
    createElement(TemplateSender, {
      state: snapshot,
      disabled: false,
      run: async () => true,
    }),
  );
  expect(empty).toContain("No approved templates");
  expect(empty).not.toContain('open=""');
  expect(empty).not.toContain('type="radio"');
});

it("validates and retains template snapshots through message status updates", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 2, type: "message_changed", data: message }),
    ),
  );
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 3,
        type: "message_changed",
        data: { ...message, status: "read" },
      }),
    ),
  );
  expect(model.snapshot?.data.messages).toHaveLength(1);
  expect(model.snapshot?.data.messages[0]?.template).toEqual(message.template);
  expect(model.snapshot?.data.messages[0]?.status).toBe("read");
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 4,
        type: "message_changed",
        data: { ...message, template: { ...message.template, header: 1 } },
      }),
    ),
  ).toThrow();
  const fault = {
    id: "fault.1",
    recipient: null,
    message_type: "template",
    remaining: 1,
    code: 131026,
    mode: "async",
  };
  expect(
    parseEvent(JSON.stringify({ id: 5, type: "faults_changed", data: [fault] }))
      .type,
  ).toBe("faults_changed");
});

it("renders frozen template content safely even after the definition is deleted", () => {
  const state = {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  };
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(html).toContain("Template · order_update · en_US");
  for (const text of [
    "&lt;Hello&gt;",
    "Hi &lt;script&gt; {{2}}",
    "&lt;Footer&gt;",
  ])
    expect(html).toContain(text);
  expect(html).not.toContain("<script>");
});
