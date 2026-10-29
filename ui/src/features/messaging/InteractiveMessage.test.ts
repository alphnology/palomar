import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  isInteractive,
  isInteractiveReply,
} from "../../lib/protocol/interactive";
import { InteractiveMessage } from "./InteractiveMessage";
import { parseEvent } from "../../protocol";
import type { Message } from "../../protocol";

const content = {
  type: "button",
  body: { text: "Choose" },
  action: {
    buttons: [{ type: "reply", reply: { id: "yes", title: "<Yes>" } }],
  },
} as const;
it("validates interactive variants and live payloads", () => {
  expect(isInteractive(content)).toBe(true);
  expect(isInteractive({ ...content, type: "list" })).toBe(false);
  expect(isInteractive({ ...content, action: { buttons: [] } })).toBe(false);
  expect(
    isInteractiveReply({
      type: "button_reply",
      button_reply: { id: "yes", title: "Yes" },
    }),
  ).toBe(true);
  expect(
    isInteractiveReply({
      type: "button_reply",
      button_reply: { id: 42, title: "Yes" },
    }),
  ).toBe(false);
  expect(
    parseEvent(
      JSON.stringify({
        id: 1,
        type: "message_changed",
        data: {
          id: "m1",
          phone_number_id: "phone",
          wa_id: "user",
          direction: "outbound",
          body: "Choose",
          status: "delivered",
          timestamp: "1",
          error: null,
          callback_data: null,
          reply_to: null,
          rich: { type: "interactive", data: content },
        },
      }),
    ).type,
  ).toBe("message_changed");
});
it("renders escaped choices and disables interaction when disconnected", () => {
  const message = {
    rich: { type: "interactive", data: content },
    id: "m1",
  } as unknown as Message;
  const html = renderToStaticMarkup(
    createElement(InteractiveMessage, {
      message,
      disabled: true,
      reply: async () => {},
    }),
  );
  expect(html).toContain("&lt;Yes&gt;");
  expect(html).toContain("disabled");
});
