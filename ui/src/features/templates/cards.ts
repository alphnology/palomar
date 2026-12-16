import type { Template, TemplateComponent } from "../../lib/protocol";
import { templateVariables } from "./preview";

// What a carousel send asks for. Media cards each take a header, their body variables
// and their button values; product cards take a list of products, one card each.
export interface CardField {
  card: number;
  kind: "header" | "body" | "url" | "payload" | "products" | "urls";
  button?: number;
  label: string;
  required: boolean;
}
type Card = { components: TemplateComponent[] };

export function templateCards(template: Template): Card[] {
  const carousel = template.components.find(
    (component) => component.type === "CAROUSEL",
  );
  return carousel?.type === "CAROUSEL" ? carousel.cards : [];
}
function cardHeader(card: Card) {
  const header = card.components.find(
    (component) => component.type === "HEADER",
  );
  return header?.type === "HEADER" ? header : undefined;
}
function cardBody(card: Card) {
  const body = card.components.find((component) => component.type === "BODY");
  return body?.type === "BODY" ? body.text : "";
}
function cardButtons(card: Card) {
  const buttons = card.components.find(
    (component) => component.type === "BUTTONS",
  );
  return buttons?.type === "BUTTONS" ? buttons.buttons : [];
}
export function productCards(template: Template): boolean {
  const [first] = templateCards(template);
  return first !== undefined && cardHeader(first)?.format === "PRODUCT";
}

export function cardFields(template: Template): CardField[] {
  const cards = templateCards(template);
  const format = template.parameter_format;
  if (productCards(template)) {
    const fields: CardField[] = [
      {
        card: -1,
        kind: "products",
        label: "Card product retailer IDs, comma-separated (2 to 10)",
        required: true,
      },
    ];
    // Product cards share their components, so one URL variable per product.
    cardButtons(cards[0]!).forEach((button, index) => {
      if (button.type === "URL" && templateVariables(button.url, format).length)
        fields.push({
          card: -1,
          kind: "urls",
          button: index,
          label: `URL variables for “${button.text}”, comma-separated, one per product`,
          required: true,
        });
    });
    return fields;
  }
  return cards.flatMap((card, index): CardField[] => {
    const name = `Card ${index + 1}`;
    const header = cardHeader(card)?.format.toLowerCase() ?? "media";
    const fields: CardField[] = [
      {
        card: index,
        kind: "header",
        label: `${name} header ${header} media ID or https link`,
        required: true,
      },
    ];
    templateVariables(cardBody(card), format).forEach((variable, at) =>
      fields.push({
        card: index,
        kind: "body",
        label: `${name} body variable ${format === "NAMED" ? variable : at + 1}`,
        required: true,
      }),
    );
    cardButtons(card).forEach((button, at) => {
      if (button.type === "URL" && templateVariables(button.url, format).length)
        fields.push({
          card: index,
          kind: "url",
          button: at,
          label: `${name} URL variable for “${button.text}”`,
          required: true,
        });
      if (button.type === "QUICK_REPLY")
        fields.push({
          card: index,
          kind: "payload",
          button: at,
          label: `${name} optional payload for “${button.text}”`,
          required: false,
        });
    });
    return fields;
  });
}

const list = (value: string) =>
  value
    .split(/[\s,]+/)
    .map((item) => item.trim())
    .filter(Boolean);

function text(template: Template, source: string, values: string[]) {
  const names = templateVariables(source, template.parameter_format);
  return values.map((value, index) =>
    template.parameter_format === "NAMED"
      ? { type: "text", parameter_name: names[index], text: value }
      : { type: "text", text: value },
  );
}

// The send's carousel component, from the values of cardFields in order.
export function carouselComponent(
  template: Template,
  values: string[],
  catalogId?: string | null,
) {
  const cards = templateCards(template);
  if (!cards.length) return null;
  const fields = cardFields(template);
  const value = (index: number) => values[index] ?? "";
  if (productCards(template)) {
    const products = list(value(0));
    const urls = fields.flatMap((field, index) =>
      field.kind === "urls"
        ? [{ button: field.button ?? 0, values: list(value(index)) }]
        : [],
    );
    return {
      type: "carousel",
      cards: products.map((product, card) => ({
        card_index: card,
        components: [
          {
            type: "header",
            parameters: [
              {
                type: "product",
                product: {
                  product_retailer_id: product,
                  catalog_id: catalogId ?? "",
                },
              },
            ],
          },
          ...urls.map((url) => ({
            type: "button",
            sub_type: "url",
            index: url.button,
            parameters: text(
              template,
              cardButtons(cards[0]!).flatMap((button) =>
                button.type === "URL" ? [button.url] : [],
              )[0] ?? "",
              [url.values[card] ?? ""],
            ),
          })),
        ],
      })),
    };
  }
  return {
    type: "carousel",
    cards: cards.map((card, index) => {
      const own = fields.flatMap((field, at) =>
        field.card === index ? [{ field, value: value(at) }] : [],
      );
      const kind = cardHeader(card)?.format.toLowerCase() ?? "image";
      const header = own.find(({ field }) => field.kind === "header")?.value;
      const body = own.filter(({ field }) => field.kind === "body");
      const buttons = cardButtons(card);
      return {
        card_index: index,
        components: [
          {
            type: "header",
            parameters: [
              {
                type: kind,
                [kind]: /^https?:\/\//i.test(header ?? "")
                  ? { link: header }
                  : { id: header },
              },
            ],
          },
          ...(body.length
            ? [
                {
                  type: "body",
                  parameters: text(
                    template,
                    cardBody(card),
                    body.map(({ value }) => value),
                  ),
                },
              ]
            : []),
          ...own.flatMap(({ field, value }): object[] => {
            const button = buttons[field.button ?? -1];
            if (field.kind === "url" && button?.type === "URL")
              return [
                {
                  type: "button",
                  sub_type: "url",
                  index: field.button,
                  parameters: text(template, button.url, [value]),
                },
              ];
            if (field.kind === "payload" && value)
              return [
                {
                  type: "button",
                  sub_type: "quick_reply",
                  index: field.button,
                  parameters: [{ type: "payload", payload: value }],
                },
              ];
            return [];
          }),
        ],
      };
    }),
  };
}
