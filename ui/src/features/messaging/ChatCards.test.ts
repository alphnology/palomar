import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { Message } from "../../protocol";
import { quotedPart } from "./ConversationActions";
import { StructuredDetails, initials } from "./StructuredMessages";

const carousel = {
  id: "c1",
  direction: "outbound",
  status: "delivered",
  rich: {
    type: "interactive",
    data: {
      type: "carousel",
      body: { text: "Today's drinks" },
      action: {
        cards: [
          {
            card_index: 0,
            type: "cta_url",
            header: {
              type: "image",
              image: { link: "https://shop.test/latte.png" },
            },
            body: { text: "*Latte*\nSteamed milk." },
            action: {
              buttons: [
                {
                  type: "quick_reply",
                  quick_reply: { id: "latte-add", title: "Add to order" },
                },
              ],
            },
          },
        ],
      },
    },
  },
} as unknown as Message;

it("quotes the tapped carousel card with its title, text and picture", () => {
  const tap = {
    rich: {
      type: "button",
      data: { payload: "latte-add", text: "Add to order" },
    },
  } as unknown as Message;
  expect(quotedPart(tap, carousel)).toEqual({
    title: "Latte",
    text: "Steamed milk.",
    image: "https://shop.test/latte.png",
  });
  // Until Palomar has checked the card's link, the quote shows no picture.
  expect(
    quotedPart(tap, { ...carousel, status: "accepted" } as Message)?.image,
  ).toBeUndefined();
});

it("quotes a header above the body", () => {
  const buttons = {
    rich: {
      type: "interactive",
      data: {
        type: "button",
        header: { type: "text", text: "Order #1042" },
        body: { text: "Ready for pickup." },
        action: { buttons: [] },
      },
    },
  } as unknown as Message;
  expect(quotedPart({} as Message, buttons)).toEqual({
    title: "Order #1042",
    text: "Ready for pickup.",
  });
});

const render = (message: object, userName?: string) =>
  renderToStaticMarkup(
    createElement(StructuredDetails, {
      message: message as Message,
      userName,
    }),
  );

it("draws a location as a map with the place name linking to the map", () => {
  const html = render({
    rich: {
      type: "location",
      data: {
        latitude: 18.47,
        longitude: -69.93,
        name: "Test shop",
        address: "Main St",
      },
    },
  });
  expect(html).toContain('class="wa-map"');
  expect(html).toContain(
    'href="https://www.google.com/maps/search/?api=1&amp;query=18.47,-69.93"',
  );
  expect(html).toContain(">Test shop</a>");
  expect(html).toContain("Main St");
});

it("draws contacts and a shared number as contact cards with initials", () => {
  expect(initials("Test Support")).toBe("TS");
  expect(initials("Ana")).toBe("A");
  expect(initials("Mary Jane Smith")).toBe("MS");
  expect(initials("+1 555")).toBe("#");
  const contacts = render({
    rich: {
      type: "contacts",
      data: [
        {
          name: { formatted_name: "Test Support" },
          phones: [{ phone: "+15550100002", type: "WORK" }],
        },
      ],
    },
  });
  expect(contacts).toContain(
    'class="wa-contact-avatar" aria-hidden="true">TS<',
  );
  expect(contacts).toContain("+15550100002");
  const share = render(
    { rich: { type: "contact_share", data: { wa_id: "15551230001" } } },
    "Ana",
  );
  expect(share).toContain(">A<");
  expect(share).toContain("<strong>Ana</strong>");
  expect(share).toContain("+15551230001");
});
