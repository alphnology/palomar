import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  TemplateSender,
  headerInputs,
  templateSendPayload,
  variableCount,
} from "./TemplateSender";
import { fields, templateComponents } from "./form";
import { Simulator } from "../../app";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";
import type { Message, Template, TemplateComponent } from "../../protocol";

const template: Template = {
  waba_id: "1000000000000101",
  id: "2000000000000001",
  name: "order_update",
  language: "en_US",
  category: "UTILITY",
  parameter_format: "POSITIONAL",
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

it("sends named parameters with the parameter_name each value fills", () => {
  const named: Template = {
    ...template,
    parameter_format: "NAMED",
    components: [
      {
        type: "BODY",
        text: "Thank you, {{first_name}}! Order {{order_number}}.",
      },
    ],
  };
  expect(
    variableCount(
      "Thank you, {{first_name}}! Order {{order_number}}.",
      "NAMED",
    ),
  ).toBe(2);
  expect(
    templateSendPayload(named, "15551230001", [], ["Jessica", "SKBUP2-4CPIG9"])
      .template.components,
  ).toEqual([
    {
      type: "body",
      parameters: [
        { type: "text", parameter_name: "first_name", text: "Jessica" },
        { type: "text", parameter_name: "order_number", text: "SKBUP2-4CPIG9" },
      ],
    },
  ]);
});

const withButtons: Template = {
  ...template,
  components: [
    { type: "BODY", text: "Shop now." },
    {
      type: "BUTTONS",
      buttons: [
        { type: "QUICK_REPLY", text: "Unsubscribe" },
        { type: "QUICK_REPLY", text: "Stop" },
        {
          type: "URL",
          text: "Shop Now",
          url: "https://shop.test/?promo={{1}}",
          example: ["summer"],
        },
        { type: "URL", text: "Help", url: "https://shop.test/help" },
        { type: "PHONE_NUMBER", text: "Call", phone_number: "15550051310" },
        { type: "COPY_CODE", example: "250FF" },
      ],
    },
  ],
};

it("sends url, copy-code and optional quick-reply button components by index", () => {
  expect(
    templateSendPayload(
      withButtons,
      "15551230001",
      [],
      [],
      ["", "stop-promos", "Gon%C3%A7alves", "", "", "WINTER25"],
    ).template.components,
  ).toEqual([
    {
      type: "button",
      sub_type: "quick_reply",
      index: 1,
      parameters: [{ type: "payload", payload: "stop-promos" }],
    },
    {
      type: "button",
      sub_type: "url",
      index: 2,
      parameters: [{ type: "text", text: "Gon%C3%A7alves" }],
    },
    {
      type: "button",
      sub_type: "copy_code",
      index: 5,
      parameters: [{ type: "coupon_code", coupon_code: "WINTER25" }],
    },
  ]);
  const html = renderToStaticMarkup(
    createElement(TemplateSender, {
      state: {
        ...snapshot,
        data: { ...snapshot.data, templates: { [template.id]: withButtons } },
      },
      disabled: false,
      run: async () => true,
    }),
  );
  for (const label of [
    "URL variable for “Shop Now”",
    "Coupon code to copy",
    "Optional payload for “Stop”",
    "Copy offer code",
  ])
    expect(html).toContain(label);
  expect(html).not.toContain("URL variable for “Help”");
});

it("renders delivered template buttons, taps quick replies and refuses script links", () => {
  const delivered: Message = {
    ...message,
    template: {
      ...message.template!,
      buttons: [
        { type: "quick_reply", text: "Stop", payload: "stop-promos" },
        { type: "url", text: "Shop", url: "https://shop.test/?promo=a" },
        { type: "url", text: "Bad", url: "javascript:alert(1)" },
        { type: "phone_number", text: "Call", phone_number: "15550051310" },
        { type: "copy_code", code: "WINTER25" },
      ],
    },
  };
  const parsed = parseEvent(
    JSON.stringify({ id: 1, type: "message_changed", data: delivered }),
  );
  expect(parsed.type).toBe("message_changed");
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 2,
        type: "message_changed",
        data: {
          ...delivered,
          template: { ...delivered.template, buttons: [{ type: "url" }] },
        },
      }),
    ),
  ).toThrow();
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: {
        ...initialModel,
        snapshot: {
          ...snapshot,
          data: { ...snapshot.data, messages: [delivered] },
        },
      },
      connected: true,
    }),
  );
  expect(html).toContain('href="https://shop.test/?promo=a"');
  expect(html).not.toContain("javascript:");
  for (const text of [
    "Stop",
    "Bad",
    "Call · 15550051310",
    "Copy offer code WINTER25",
  ])
    expect(html).toContain(text);
});

const withHeader = (header: TemplateComponent): Template => ({
  ...template,
  components: [header, { type: "BODY", text: "Your order is ready." }],
});

it("sends media headers by uploaded ID or link and location headers by coordinates", () => {
  const image = withHeader({
    type: "HEADER",
    format: "IMAGE",
    example: { header_handle: ["4::h"] },
  });
  expect(headerInputs(image)).toEqual(["Header image media ID or https link"]);
  const header = (values: string[], target: Template = image) =>
    templateSendPayload(target, "15551230001", values, []).template
      .components?.[0];
  expect(header(["media.palomar.0000000000000004"])).toEqual({
    type: "header",
    parameters: [
      { type: "image", image: { id: "media.palomar.0000000000000004" } },
    ],
  });
  expect(header(["https://shop.test/a.png"])).toEqual({
    type: "header",
    parameters: [{ type: "image", image: { link: "https://shop.test/a.png" } }],
  });
  const location = withHeader({ type: "HEADER", format: "LOCATION" });
  expect(headerInputs(location)).toHaveLength(4);
  expect(header(["37.44", "-122.16", "Philz Coffee", ""], location)).toEqual({
    type: "header",
    parameters: [
      {
        type: "location",
        location: {
          latitude: "37.44",
          longitude: "-122.16",
          name: "Philz Coffee",
        },
      },
    ],
  });
  expect(
    templateComponents({
      parameterFormat: "POSITIONAL",
      headerFormat: "VIDEO",
      headerHandle: "4::video",
      header: "ignored",
      headerExample: "",
      body: "Hi",
      bodyExamples: "",
      footer: "",
    })[0],
  ).toEqual({
    type: "HEADER",
    format: "VIDEO",
    example: { header_handle: ["4::video"] },
  });
});

it("shows linked header media without loading it and location headers as places", () => {
  const linked: Message = {
    ...message,
    template: {
      ...message.template!,
      header: null,
      header_attachment: {
        type: "link",
        kind: "image",
        link: "https://shop.test/a.png",
      },
    },
  };
  const placed: Message = {
    ...message,
    id: "wamid.template.2",
    template: {
      ...message.template!,
      header: null,
      header_attachment: {
        type: "location",
        location: { latitude: 37.44, longitude: -122.16, name: "Philz Coffee" },
      },
    },
  };
  for (const data of [linked, placed])
    expect(
      parseEvent(JSON.stringify({ id: 1, type: "message_changed", data })).type,
    ).toBe("message_changed");
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: {
        ...initialModel,
        snapshot: {
          ...snapshot,
          data: { ...snapshot.data, messages: [linked, placed] },
        },
      },
      connected: true,
    }),
  );
  expect(html).toContain("Sent by link; the simulator does not load it.");
  expect(html).not.toContain('src="https://shop.test/a.png"');
  expect(html).toContain("Philz Coffee");
});

it("keeps offer and permission components and sends the offer's expiration", () => {
  const base = {
    parameterFormat: "POSITIONAL" as const,
    header: "",
    headerExample: "",
    body: "Use the code",
    bodyExamples: "",
    footer: "",
  };
  const offerComponents = templateComponents({
    ...base,
    special: "limited_time_offer",
    offerText: "Expiring offer!",
    offerExpires: true,
    buttons: [{ type: "COPY_CODE", example: "CARIBE25" }],
  });
  expect(offerComponents[0]).toEqual({
    type: "limited_time_offer",
    limited_time_offer: { text: "Expiring offer!", has_expiration: true },
  });
  const offer: Template = {
    ...template,
    category: "MARKETING",
    components: offerComponents,
  };
  expect(fields(offer)).toMatchObject({
    special: "limited_time_offer",
    offerText: "Expiring offer!",
    offerExpires: true,
  });
  const payload = templateSendPayload(
    offer,
    "15551230001",
    [],
    [],
    ["CARIBE25"],
    1698562800000,
  );
  expect(payload.template.components?.[0]).toEqual({
    type: "limited_time_offer",
    parameters: [
      {
        type: "limited_time_offer",
        limited_time_offer: { expiration_time_ms: 1698562800000 },
      },
    ],
  });
  const permission = templateComponents({
    ...base,
    special: "call_permission_request",
  });
  expect(permission.at(-1)).toEqual({ type: "call_permission_request" });
  expect(fields({ ...template, components: permission }).special).toBe(
    "call_permission_request",
  );
});

it("sends catalog products, multi-product sections and every carousel card", () => {
  const marketing = (components: TemplateComponent[]): Template => ({
    ...template,
    category: "MARKETING",
    components,
  });
  const body: TemplateComponent = { type: "BODY", text: "Shop now" };
  const single = marketing([
    { type: "HEADER", format: "PRODUCT" },
    body,
    { type: "BUTTONS", buttons: [{ type: "SPM", text: "View" }] },
  ]);
  expect(headerInputs(single)).toEqual(["Header product retailer ID"]);
  expect(
    templateSendPayload(single, "1555", ["sku1"], [], [], undefined, {
      catalogId: "301",
    }).template.components,
  ).toEqual([
    {
      type: "header",
      parameters: [
        {
          type: "product",
          product: { product_retailer_id: "sku1", catalog_id: "301" },
        },
      ],
    },
  ]);
  const multi = marketing([
    body,
    { type: "BUTTONS", buttons: [{ type: "MPM", text: "View items" }] },
  ]);
  expect(
    templateSendPayload(multi, "1555", [], [], ["sku1, sku2"]).template
      .components,
  ).toEqual([
    {
      type: "button",
      sub_type: "mpm",
      index: 0,
      parameters: [
        {
          type: "action",
          action: {
            thumbnail_product_retailer_id: "sku1",
            sections: [
              {
                product_items: [
                  { product_retailer_id: "sku1" },
                  { product_retailer_id: "sku2" },
                ],
              },
            ],
          },
        },
      ],
    },
  ]);
  const catalog = marketing([
    body,
    { type: "BUTTONS", buttons: [{ type: "CATALOG", text: "View catalog" }] },
  ]);
  expect(
    templateSendPayload(catalog, "1555", [], [], [""]).template.components,
  ).toBeUndefined();

  const card: { components: TemplateComponent[] } = {
    components: [
      { type: "HEADER", format: "IMAGE", example: { header_handle: ["4::a"] } },
      { type: "BODY", text: "Meet {{1}}" },
      {
        type: "BUTTONS",
        buttons: [
          { type: "QUICK_REPLY", text: "More" },
          { type: "URL", text: "Shop", url: "https://a.test/{{1}}" },
        ],
      },
    ],
  };
  const media = marketing([body, { type: "CAROUSEL", cards: [card, card] }]);
  const values = [
    "media-1",
    "Aloe",
    "",
    "aloe",
    "https://a.test/b.png",
    "Echeveria",
    "more",
    "echeveria",
  ];
  expect(
    templateSendPayload(media, "1555", [], [], [], undefined, {
      cards: values,
    }).template.components,
  ).toEqual([
    {
      type: "carousel",
      cards: [
        {
          card_index: 0,
          components: [
            {
              type: "header",
              parameters: [{ type: "image", image: { id: "media-1" } }],
            },
            { type: "body", parameters: [{ type: "text", text: "Aloe" }] },
            {
              type: "button",
              sub_type: "url",
              index: 1,
              parameters: [{ type: "text", text: "aloe" }],
            },
          ],
        },
        {
          card_index: 1,
          components: [
            {
              type: "header",
              parameters: [
                { type: "image", image: { link: "https://a.test/b.png" } },
              ],
            },
            { type: "body", parameters: [{ type: "text", text: "Echeveria" }] },
            {
              type: "button",
              sub_type: "quick_reply",
              index: 0,
              parameters: [{ type: "payload", payload: "more" }],
            },
            {
              type: "button",
              sub_type: "url",
              index: 1,
              parameters: [{ type: "text", text: "echeveria" }],
            },
          ],
        },
      ],
    },
  ]);
  const product: { components: TemplateComponent[] } = {
    components: [
      { type: "HEADER", format: "PRODUCT" },
      { type: "BUTTONS", buttons: [{ type: "SPM", text: "View" }] },
    ],
  };
  const products = marketing([
    body,
    { type: "CAROUSEL", cards: [product, product] },
  ]);
  const sent = templateSendPayload(products, "1555", [], [], [], undefined, {
    catalogId: "301",
    cards: ["sku1, sku2, sku3"],
  }).template.components?.[0] as { cards: { card_index: number }[] };
  expect(sent.cards.map((card) => card.card_index)).toEqual([0, 1, 2]);
  // Editing a carousel template keeps its cards, which the editor does not show.
  expect(
    templateComponents(
      { ...fields(media), body: "Shop again" },
      media.components,
    ).find((component) => component.type === "CAROUSEL"),
  ).toEqual({ type: "CAROUSEL", cards: [card, card] });
});
