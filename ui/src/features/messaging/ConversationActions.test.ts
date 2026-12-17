import { Simulator } from "../../app";
import { initialModel } from "../../protocol";
import { snapshot } from "../../test/fixtures";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  indexReactions,
  quotedMessage,
  messagePreview,
  ReplyQuote,
  MessageActions,
} from "./ConversationActions";
import { parseEvent } from "../../protocol";
import type { Message } from "../../protocol";

const message: Message = {
  id: "m1",
  phone_number_id: "phone",
  wa_id: "user",
  direction: "outbound",
  body: "<Hello>",
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  callback_data: null,
  reply_to: null,
};
function reaction(
  id: string,
  emoji: string,
  direction: Message["direction"] = "inbound",
): Message {
  return {
    ...message,
    id,
    direction,
    body: emoji,
    rich: { type: "reaction", data: { message_id: message.id, emoji } },
  };
}
it("replaces and removes reactions independently for each author and conversation", () => {
  const history = [
    message,
    reaction("r1", "👍"),
    reaction("r2", "❤️", "outbound"),
    reaction("r3", "😂"),
    { ...reaction("r4", "😢"), wa_id: "other-user" },
    { ...reaction("r5", "😮"), phone_number_id: "other-phone" },
    { ...reaction("r6", "🙏"), status: "failed" as const },
    { ...reaction("r7", "🙏"), status: "accepted" as const },
  ];
  const index = indexReactions(history, message.phone_number_id, message.wa_id);
  expect([...index.get(message.id)!]).toEqual([
    ["inbound", "😂"],
    ["outbound", "❤️"],
  ]);
  history.push(reaction("r8", ""));
  expect([
    ...indexReactions(history, message.phone_number_id, message.wa_id).get(
      message.id,
    )!,
  ]).toEqual([["outbound", "❤️"]]);
  expect(index.get(message.id)?.get("inbound")).toBe("😂");
});
it("quotes only parents belonging to the same user and business number", () => {
  const reply = { ...message, id: "reply", reply_to: message.id };
  expect(quotedMessage(reply, new Map([[message.id, message]]))).toBe(message);
  expect(
    quotedMessage(
      reply,
      new Map([[message.id, { ...message, wa_id: "other" }]]),
    ),
  ).toBeUndefined();
  expect(
    quotedMessage(
      reply,
      new Map([[message.id, { ...message, phone_number_id: "other" }]]),
    ),
  ).toBeUndefined();
  const html = renderToStaticMarkup(
    createElement(ReplyQuote, { message: reply, parent: message }),
  );
  expect(html).toContain("&lt;Hello&gt;");
  expect(html).not.toContain("<Hello>");
  expect(
    renderToStaticMarkup(
      createElement(ReplyQuote, { message: reply, parent: undefined }),
    ),
  ).toContain("Original message unavailable");
  expect(
    messagePreview({
      ...message,
      body: "",
      media: {
        id: "file",
        kind: "image",
        filename: "image.png",
        mime_type: "image/png",
        sha256: "a".repeat(64),
        file_size: 10,
      },
    }),
  ).toBe("image.png");
});
it("renders separate badges and disables actions while offline", () => {
  const html = renderToStaticMarkup(
    createElement(MessageActions, {
      message,
      reactions: new Map<Message["direction"], string>([
        ["inbound", "👍🏽"],
        ["outbound", "❤️"],
      ]),
      disabled: true,
      onReply: () => {},
      onReaction: () => {},
    }),
  );
  expect(html).toContain("User reaction 👍🏽");
  expect(html).toContain("Business reaction ❤️");
  expect(html).toContain("Remove reaction 👍🏽");
  expect(html).toContain("disabled");
});
it("validates reaction events and preserves target IDs and Unicode strings", () => {
  const event = { id: 1, type: "message_changed", data: reaction("r1", "👩‍👩‍👧‍👦") };
  expect(parseEvent(JSON.stringify(event))).toEqual(event);
  expect(() =>
    parseEvent(
      JSON.stringify({
        ...event,
        data: {
          ...event.data,
          rich: { type: "reaction", data: { message_id: 42, emoji: "👍" } },
        },
      }),
    ),
  ).toThrow();
});

it("renders quotes and badges while hiding reaction records as standalone messages", () => {
  const original = {
    ...message,
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
  };
  const action = {
    ...reaction("r1", "👍"),
    phone_number_id: original.phone_number_id,
    wa_id: original.wa_id,
  };
  const reply: Message = {
    ...original,
    id: "reply",
    direction: "inbound",
    reply_to: original.id,
    body: "Follow-up",
  };
  const state = {
    ...snapshot,
    data: { ...snapshot.data, messages: [original, action, reply] },
  };
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(html.match(/class="message-bubble/g)).toHaveLength(2);
  expect(html).toContain('aria-label="User reaction 👍"');
  expect(html).toContain(
    '<blockquote class="reply-quote"><span><small>Emulator Business</small><p>&lt;Hello&gt;</p>',
  );
});
