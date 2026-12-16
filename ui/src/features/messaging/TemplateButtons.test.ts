import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { Message, RenderedTemplate } from "../../protocol";
import { OfferDetails, TapTargets, TemplateButtons } from "./TemplateButtons";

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
