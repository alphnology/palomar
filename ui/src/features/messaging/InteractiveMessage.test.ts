import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  isInteractive,
  isInteractiveReply,
} from "../../lib/protocol/interactive";
import { InteractiveMessage } from "./InteractiveMessage";
import { PartsBelow } from "./ChatCards";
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
  // WhatsApp hangs reply buttons under the bubble, so they are not in it.
  expect(
    renderToStaticMarkup(
      createElement(InteractiveMessage, {
        message,
        disabled: true,
        reply: async () => {},
      }),
    ),
  ).not.toContain("Yes");
  const html = renderToStaticMarkup(
    createElement(PartsBelow, {
      message,
      disabled: true,
      reply: async () => {},
      token: "",
    }),
  );
  expect(html).toContain('class="wa-reply-buttons"');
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
const bubble = (data: unknown, status = "delivered") =>
  renderToStaticMarkup(
    createElement(InteractiveMessage, {
      message: {
        rich: { type: "interactive", data },
        id: "m2",
        phone_number_id: "phone",
        wa_id: "user",
        direction: "outbound",
        body: "",
        status,
        timestamp: "1",
        error: null,
        callback_data: null,
        reply_to: null,
      } as Message,
      disabled: false,
      reply: async () => undefined,
    }),
  );

it("validates CTA URL messages and shows a linked header once Palomar checked it", () => {
  expect(isInteractive(cta)).toBe(true);
  expect(isInteractive(request)).toBe(true);
  expect(
    isInteractive({ ...request, header: { type: "text", text: "x" } }),
  ).toBe(false);
  expect(isInteractive({ ...content, header: cta.header })).toBe(true);
  expect(
    isInteractive({
      type: "list",
      header: cta.header,
      body: { text: "Pick" },
      action: {
        button: "Open",
        sections: [{ rows: [{ id: "a", title: "A" }] }],
      },
    }),
  ).toBe(false);
  // Until Palomar has fetched and checked the link, the header only names it.
  const pending = bubble(cta, "accepted");
  expect(pending).not.toContain('src="https://shop.test/banner.png"');
  expect(pending).toContain("From shop.test");
  const html = bubble(cta);
  expect(html).toContain('href="https://shop.test/dates"');
  expect(html).toContain("See Dates");
  expect(html).toContain('src="https://shop.test/banner.png"');
  const script = bubble({
    ...cta,
    action: {
      name: "cta_url",
      parameters: { display_text: "Bad", url: "javascript:alert(1)" },
    },
  });
  expect(script).not.toContain("javascript:");
});

it("offers WhatsApp's Send location row for location requests", () => {
  const html = bubble(request);
  expect(html).toContain("Send location");
  // The picker opens in a dialog on tap.
  expect(html).toContain('aria-haspopup="dialog"');
  expect(html).not.toContain("Your latitude");
});

const permissionRequest = {
  type: "call_permission_request",
  action: { name: "call_permission_request" },
} as const;
it("validates call permission requests and replies", () => {
  expect(isInteractive(permissionRequest)).toBe(true);
  expect(
    isInteractive({ ...permissionRequest, body: { text: "May we call?" } }),
  ).toBe(true);
  expect(isInteractive({ ...permissionRequest, footer: { text: "x" } })).toBe(
    false,
  );
  expect(isInteractive({ ...content, body: undefined })).toBe(false);
  expect(
    isInteractiveReply({
      type: "call_permission_reply",
      call_permission_reply: {
        response: "accept",
        is_permanent: false,
        expiration_timestamp: "1700604800",
        response_source: "user_action",
      },
    }),
  ).toBe(true);
  expect(
    isInteractiveReply({
      type: "call_permission_reply",
      call_permission_reply: { response: "maybe" },
    }),
  ).toBe(false);
});
it("offers the user WhatsApp's three call permission answers", async () => {
  const sent: unknown[] = [];
  const message = {
    rich: { type: "interactive", data: permissionRequest },
    id: "wamid.request",
  } as unknown as Message;
  const html = renderToStaticMarkup(
    createElement(InteractiveMessage, {
      message,
      disabled: false,
      reply: async (body) => {
        sent.push(body);
      },
    }),
  );
  expect(html).toContain("Allow for 7 days");
  expect(html).toContain("Always allow");
  expect(html).toContain("Don&#x27;t allow");
  expect(sent).toEqual([]);
});

it("renders voice call, address, contact request and carousel messages", () => {
  const render = (data: unknown) =>
    renderToStaticMarkup(
      createElement(InteractiveMessage, {
        message: {
          rich: { type: "interactive", data },
          id: "m1",
        } as unknown as Message,
        disabled: false,
        reply: async () => {},
      }),
    );
  const call = {
    type: "voice_call",
    body: { text: "Call us" },
    action: { name: "voice_call" },
  };
  expect(isInteractive(call)).toBe(true);
  expect(render(call)).toContain("Call Now");
  const address = {
    type: "address_message",
    body: { text: "Your address" },
    action: {
      name: "address_message",
      parameters: { country: "IN", values: { city: "Mumbai" } },
    },
  };
  expect(isInteractive(address)).toBe(true);
  expect(render(address)).toContain("city: Mumbai");
  const contact = {
    type: "request_contact_info",
    body: { text: "Share your contact" },
    action: { name: "request_contact_info" },
  };
  expect(isInteractive(contact)).toBe(true);
  expect(render(contact)).toContain("Send contact info");
  const carousel = {
    type: "carousel",
    body: { text: "Products" },
    action: {
      cards: [1, 0].map((index) => ({
        card_index: index,
        type: "product",
        action: { product_retailer_id: `sku${index}`, catalog_id: "301" },
      })),
    },
  };
  expect(isInteractive(carousel)).toBe(true);
  const html = renderToStaticMarkup(
    createElement(PartsBelow, {
      message: {
        rich: { type: "interactive", data: carousel },
        id: "m1",
      } as unknown as Message,
      disabled: false,
      reply: async () => {},
      token: "",
    }),
  );
  expect(render(carousel)).not.toContain("sku0");
  expect(html.indexOf("sku0")).toBeLessThan(html.indexOf("sku1"));
  expect(
    isInteractive({
      ...carousel,
      action: { cards: carousel.action.cards.slice(1) },
    }),
  ).toBe(false);
});

it("renders product, product list and catalog messages", () => {
  const render = (data: unknown) =>
    renderToStaticMarkup(
      createElement(InteractiveMessage, {
        message: {
          rich: { type: "interactive", data },
          id: "m1",
        } as unknown as Message,
        disabled: false,
        reply: async () => {},
      }),
    );
  const product = {
    type: "product",
    action: { catalog_id: "301", product_retailer_id: "sku1" },
  };
  expect(isInteractive(product)).toBe(true);
  expect(render(product)).toContain("Product sku1");
  const list = {
    type: "product_list",
    header: { type: "text", text: "Shop" },
    body: { text: "Our products" },
    action: {
      catalog_id: "301",
      sections: [
        { title: "Top", product_items: [{ product_retailer_id: "a" }] },
      ],
    },
  };
  expect(isInteractive(list)).toBe(true);
  expect(render(list)).toContain("Product a");
  const catalog = {
    type: "catalog_message",
    body: { text: "See our catalog" },
    action: { name: "catalog_message" },
  };
  expect(isInteractive(catalog)).toBe(true);
  expect(render(catalog)).toContain("View catalog");
});
