import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  ConversationDetails,
  conversationSummaries,
} from "./ConversationDetails";
import { Simulator } from "./SimulatorPage";
import { initialModel } from "../../state/model";
import { snapshot } from "../../test/fixtures";
import type { Message, Snapshot } from "../../protocol";

const phone = "1000000000000201";
const message = (
  id: string,
  direction: Message["direction"],
  extra: Partial<Message> = {},
): Message => ({
  id,
  phone_number_id: phone,
  wa_id: "15551230001",
  direction,
  body: "Hi",
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  callback_data: null,
  reply_to: null,
  ...extra,
});
const state: Snapshot = {
  ...snapshot,
  data: {
    ...snapshot.data,
    messages: [
      message("m1", "outbound"),
      message("m2", "inbound", { timestamp: "1700000600" }),
      message("m3", "outbound", { status: "failed" }),
      // Reactions are not messages in the count, and other users are not this one.
      message("m4", "inbound", {
        rich: { type: "reaction", data: { message_id: "m1", emoji: "👍" } },
      }),
      message("m5", "outbound", { wa_id: "15551230002" }),
    ],
  },
};

it("summarizes each business number the user talks to", () => {
  const [row, ...rest] = conversationSummaries(state, "15551230001");
  expect(rest).toEqual([]);
  expect(row).toMatchObject({
    phoneId: phone,
    fromBusiness: 2,
    fromUser: 1,
    failed: 1,
    blocked: false,
  });
  expect(row!.last?.getTime()).toBe(1700000600 * 1000);
  expect(conversationSummaries(state, "15551239999")).toEqual([]);
});

it("names the user and links each conversation to the portal", () => {
  const html = renderToStaticMarkup(
    createElement(ConversationDetails, {
      session: state.data.sessions["15551230001"]!,
      state,
    }),
  );
  expect(html).toContain("2 messages from the business");
  expect(html).toContain("1 message failed");
  expect(html).toContain('href="/portal/wabas/1000000000000101/messages"');
});

it("shows the details only beside a focused phone", () => {
  const sideBySide = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(sideBySide).not.toContain("conversation-details");
});
