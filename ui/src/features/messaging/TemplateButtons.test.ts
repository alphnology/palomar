import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { Message, RenderedTemplate } from "../../protocol";
import {
  OfferDetails,
  TapTargets,
  TemplateButtons,
  TemplateCarousel,
} from "./TemplateButtons";

function message(template: Partial<RenderedTemplate>): Message {
  return {
    id: "wamid.1",
    phone_number_id: "phone",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Hello",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    template: {
      id: "t1",
      name: "promo",
      language: "en_US",
      category: "MARKETING",
      header: null,
      footer: null,
      ...template,
    },
  } as Message;
}
const render = (value: Message, call?: (id: string) => Promise<unknown>) =>
  renderToStaticMarkup(
    createElement(TemplateButtons, {
      message: value,
      disabled: false,
      reply: async () => {},
      call,
    }),
  );

it("offers call and contact buttons and leaves the Flow button to its Flow", () => {
  const html = render(
    message({
      buttons: [
        { type: "flow", text: "Open flow!" },
        { type: "voice_call", text: "Call Now", ttl_minutes: 100 },
        { type: "request_contact_info" },
      ],
    }),
    async () => {},
  );
  expect(html).not.toContain("Open flow!");
  expect(html).toContain("Call Now");
  expect(html).toContain("Share phone number");
  // Without a way to call, the call button cannot be tapped.
  expect(
    render(
      message({
        buttons: [{ type: "voice_call", text: "Call Now", ttl_minutes: 100 }],
      }),
    ),
  ).toContain("disabled");
});

it("asks for call permission instead of showing buttons", () => {
  const html = render(message({ call_permission_request: true }));
  expect(html).toContain("Allow for 7 days");
  expect(html).toContain("Don&#x27;t allow");
});

it("hides an expired offer's copy code and shows the offer heading", () => {
  const offer = (expiration_time_ms: number) =>
    message({
      limited_time_offer: {
        text: "Expiring offer!",
        has_expiration: true,
        expiration_time_ms,
      },
      buttons: [{ type: "copy_code", code: "CARIBE25" }],
    });
  expect(render(offer(Date.now() + 3_600_000))).toContain("CARIBE25");
  expect(render(offer(Date.now() - 1))).not.toContain("CARIBE25");
  const details = renderToStaticMarkup(
    createElement(OfferDetails, { message: offer(Date.now() + 3_600_000) }),
  );
  expect(details).toContain("Expiring offer!");
  expect(details).toContain("Offer ends");
});

it("links tap targets only to web URLs", () => {
  const html = renderToStaticMarkup(
    createElement(TapTargets, {
      message: message({
        tap_target_configuration: [
          { url: "https://www.luckyshrubs.com/", title: "Offer Details" },
          { url: "javascript:alert(1)", title: "Unsafe" },
        ],
      }),
    }),
  );
  expect(html).toContain('href="https://www.luckyshrubs.com/"');
  expect(html).toContain("Unsafe");
  expect(html).not.toContain("javascript:");
});

it("shows catalog buttons and the products a multi-product button lists", () => {
  const html = render(
    message({
      buttons: [
        {
          type: "mpm",
          text: "View items",
          thumbnail_product_retailer_id: "sku1",
          sections: [
            {
              title: "Bundles",
              product_items: [{ product_retailer_id: "sku1" }],
            },
          ],
        },
      ],
    }),
  );
  expect(html).toContain("<summary>View items</summary>");
  expect(html).toContain("Product sku1");
  expect(
    render(
      message({
        buttons: [
          {
            type: "catalog",
            text: "View catalog",
            thumbnail_product_retailer_id: "sku9",
          },
        ],
      }),
    ),
  ).toContain("View catalog · thumbnail sku9");
});

it("draws carousel cards with their headers, bodies and tappable quick replies", () => {
  const replies: object[] = [];
  const html = renderToStaticMarkup(
    createElement(TemplateCarousel, {
      message: message({
        carousel: [
          {
            card_index: 0,
            header: {
              type: "product",
              product: { product_retailer_id: "sku1", catalog_id: "301" },
            },
            buttons: [{ type: "spm", text: "View" }],
          },
          {
            card_index: 1,
            header: {
              type: "link",
              kind: "image",
              link: "https://a.test/b.png",
            },
            body: "Meet Aloe",
            buttons: [
              { type: "quick_reply", text: "More", payload: "more-aloe" },
            ],
          },
        ],
      }),
      disabled: false,
      reply: async (body) => {
        replies.push(body);
      },
    }),
  );
  expect(html).toContain("Product sku1");
  expect(html).toContain("Catalog 301");
  expect(html).toContain("Meet Aloe");
  expect(html).toContain(">More</button>");
  expect(html).not.toContain("disabled");
});

it("makes booking details available only after delivery", () => {
  const value = message({
    buttons: [
      {
        type: "booking_status",
        text: "View details",
        booking: { start_datetime: "2026-03-15T09:00:00Z", location: "Office" },
      },
    ],
  });
  expect(render(value)).toContain("View details");
  expect(render(value)).not.toContain("disabled");
  value.status = "sent";
  expect(render(value)).toContain("disabled");
});
