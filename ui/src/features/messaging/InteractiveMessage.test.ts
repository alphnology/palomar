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

const cta = {
  type: "cta_url",
  header: { type: "image", image: { link: "https://shop.test/banner.png" } },
  body: { text: "Tap the button below to see available dates." },
  action: {
    name: "cta_url",
    parameters: { display_text: "See Dates", url: "https://shop.test/dates" },
  },
  footer: { text: "Dates subject to change." },
} as const;
const request = {
  type: "location_request_message",
  body: { text: "Share your pickup location." },
  action: { name: "send_location" },
} as const;
const bubble = (data: unknown) =>
  renderToStaticMarkup(
    createElement(InteractiveMessage, {
      message: {
        rich: { type: "interactive", data },
        id: "m2",
        phone_number_id: "phone",
        wa_id: "user",
        direction: "outbound",
        body: "",
        status: "delivered",
        timestamp: "1",
        error: null,
        callback_data: null,
        reply_to: null,
      } as Message,
      disabled: false,
      reply: async () => undefined,
    }),
  );

it("validates and renders CTA URL messages without loading linked headers", () => {
  expect(isInteractive(cta)).toBe(true);
  expect(isInteractive(request)).toBe(true);
  expect(
    isInteractive({ ...request, header: { type: "text", text: "x" } }),
  ).toBe(false);
  expect(isInteractive({ ...content, header: cta.header })).toBe(false);
  const html = bubble(cta);
  expect(html).toContain('href="https://shop.test/dates"');
  expect(html).toContain("See Dates");
  expect(html).not.toContain('src="https://shop.test/banner.png"');
  expect(html).toContain("the simulator does not load it");
  const script = bubble({
    ...cta,
    action: {
      name: "cta_url",
      parameters: { display_text: "Bad", url: "javascript:alert(1)" },
    },
  });
  expect(script).not.toContain("javascript:");
});

it("offers a location form for location requests", () => {
  const html = bubble(request);
  for (const label of ["Your latitude", "Your longitude", "Send location"])
    expect(html).toContain(label);
});
