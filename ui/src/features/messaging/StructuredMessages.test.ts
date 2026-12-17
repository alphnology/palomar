import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { StructuredDetails, flowAnswers } from "./StructuredMessages";
import { messagePreview } from "./ConversationActions";
import type { Message } from "../../protocol";

const invitation: Message = {
  id: "wamid.flow",
  phone_number_id: "phone",
  wa_id: "user",
  direction: "outbound",
  body: "Please complete this survey.",
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  callback_data: null,
  reply_to: null,
  flow: {
    id: "1",
    name: "Customer survey",
    mode: "draft",
    token: "token",
    header: null,
    footer: null,
    cta: "Open survey",
    screen: "DETAILS",
    data: {},
    definition: { version: "7.3", screens: [] },
  },
};
const answers = JSON.stringify({
  flow_token: "token",
  full_name: "Ana",
  confirmed: true,
  extras: ["gift", "card"],
});
const response: Message = {
  ...invitation,
  id: "wamid.reply",
  direction: "inbound",
  body: "Sent",
  flow: undefined,
  reply_to: invitation.id,
  rich: {
    type: "nfm_reply",
    data: {
      name: "flow",
      body: "Sent",
      response_json: answers,
    },
  },
};

it("reads a Flow response's answers without its token", () => {
  expect(flowAnswers(answers)).toEqual([
    ["Full name", "Ana"],
    ["Confirmed", "Yes"],
    ["Extras", "gift, card"],
  ]);
  expect(flowAnswers("not json")).toBeNull();
  expect(flowAnswers("[1]")).toBeNull();
});

it("shows a completed Flow as a sent response with its button text", () => {
  const html = renderToStaticMarkup(
    createElement(StructuredDetails, { message: response, parent: invitation }),
  );
  expect(html).toContain("Response sent");
  expect(html).toContain("Open survey");
  expect(html).toContain("View response");
  expect(html).toContain("<dt>Full name</dt><dd>Ana</dd>");
  expect(html).not.toContain("flow_token");
  expect(html).not.toContain("Flow response<");
  // Without the invitation it still reads naturally, and raw JSON stays reachable.
  const orphan = renderToStaticMarkup(
    createElement(StructuredDetails, {
      message: {
        ...response,
        rich: {
          type: "nfm_reply",
          data: { name: "flow", body: "Sent", response_json: "{bad" },
        },
      },
    }),
  );
  expect(orphan).toContain("Response sent");
  expect(orphan).toContain("<pre>{bad</pre>");
  expect(messagePreview(response)).toBe("Flow response sent");
});
