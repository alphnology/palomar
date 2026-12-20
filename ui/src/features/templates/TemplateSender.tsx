import { BookingFields } from "./BookingFields";
import {
  appointmentValues,
  bookingButton,
  emptyAppointment,
  type Appointment,
} from "./booking";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, Choices } from "../../components/ui/Primitives";
import { templatePreview, templateVariables } from "./preview";
import { useState } from "react";
import type { FormEvent } from "react";
import type {
  Snapshot,
  Template,
  TemplateButton,
  TemplateComponent,
} from "../../protocol";
import { Form } from "../../components/ui/Form";
import { cardFields, carouselComponent, templateCards } from "./cards";
import {
  authenticationSendPayload,
  authenticationText,
} from "./authentication";

export function variableCount(
  text: string,
  format: Template["parameter_format"] = "POSITIONAL",
): number {
  return templateVariables(text, format).length;
}
function headerOf(template: Template) {
  return template.components.find(
    (component): component is Extract<TemplateComponent, { type: "HEADER" }> =>
      component.type === "HEADER",
  );
}
const LOCATION_FIELDS = [
  "Header latitude",
  "Header longitude",
  "Header location name (optional)",
  "Header address (optional)",
];
// What the header asks for when sending: its text variables, one uploaded media ID
// or https link, or a location.
export function headerInputs(template: Template): string[] {
  const header = headerOf(template);
  if (!header) return [];
  if (header.format === "LOCATION") return LOCATION_FIELDS;
  if (header.format === "PRODUCT") return ["Header product retailer ID"];
  if (header.format !== "TEXT")
    return [`Header ${header.format.toLowerCase()} media ID or https link`];
  const format = template.parameter_format;
  return templateVariables(header.text ?? "", format).map(
    (name, index) => `Header variable ${format === "NAMED" ? name : index + 1}`,
  );
}
function headerParameters(
  template: Template,
  values: string[],
  catalogId?: string | null,
) {
  const header = headerOf(template);
  // The product comes from the catalog linked to the template's account.
  if (header?.format === "PRODUCT")
    return [
      {
        type: "product",
        product: {
          product_retailer_id: values[0] ?? "",
          catalog_id: catalogId ?? "",
        },
      },
    ];
  if (header?.format === "LOCATION") {
    const [latitude, longitude, name, address] = values;
    return [
      {
        type: "location",
        location: {
          latitude,
          longitude,
          ...(name ? { name } : {}),
          ...(address ? { address } : {}),
        },
      },
    ];
  }
  if (header && header.format !== "TEXT") {
    const kind = header.format.toLowerCase();
    const value = values[0] ?? "";
    return [
      {
        type: kind,
        [kind]: /^https?:\/\//i.test(value) ? { link: value } : { id: value },
      },
    ];
  }
  return parameters(template, "HEADER", values);
}
// Named templates send each value with the parameter_name it fills.
function parameters(
  template: Template,
  kind: "HEADER" | "BODY",
  values: string[],
) {
  const text = componentText(template, kind);
  const names = templateVariables(text, template.parameter_format);
  return values.map((value, index) =>
    template.parameter_format === "NAMED"
      ? { type: "text", parameter_name: names[index], text: value }
      : { type: "text", text: value },
  );
}
function componentText(template: Template, kind: "HEADER" | "BODY") {
  const component = template.components.find(
    (component) => component.type === kind,
  );
  return component && "text" in component ? (component.text ?? "") : "";
}
export function buttonLabel(button: TemplateButton): string {
  if (button.type === "BOOKING_STATUS") return "View details";
  if (button.type === "COPY_CODE") return "Copy offer code";
  if (button.type === "REQUEST_CONTACT_INFO") return "Share phone number";
  if (button.type === "VOICE_CALL") return button.text ?? "Call Now";
  return button.text;
}
export function templateButtons(template: Template): TemplateButton[] {
  const component = template.components.find(
    (component) => component.type === "BUTTONS",
  );
  return component?.type === "BUTTONS" ? component.buttons : [];
}
// What a button needs when sending: a URL variable, coupon code or product list is
// required; a quick-reply payload or catalog thumbnail is optional.
export function buttonInput(
  button: TemplateButton,
  format: Template["parameter_format"],
): "url" | "coupon" | "payload" | "thumbnail" | "products" | null {
  if (button.type === "URL")
    return templateVariables(button.url, format).length ? "url" : null;
  if (button.type === "COPY_CODE") return "coupon";
  if (button.type === "CATALOG") return "thumbnail";
  if (button.type === "MPM") return "products";
  return button.type === "QUICK_REPLY" ? "payload" : null;
}
function buttonComponent(
  button: TemplateButton,
  index: number,
  value: string,
  format: Template["parameter_format"],
) {
  const input = buttonInput(button, format);
  if (input === "url" && button.type === "URL") {
    const [name] = templateVariables(button.url, format);
    return {
      type: "button",
      sub_type: "url",
      index,
      parameters: [
        format === "NAMED"
          ? { type: "text", parameter_name: name, text: value }
          : { type: "text", text: value },
      ],
    };
  }
  if (input === "coupon")
    return {
      type: "button",
      sub_type: "copy_code",
      index,
      parameters: [{ type: "coupon_code", coupon_code: value }],
    };
  if (input === "payload" && value)
    return {
      type: "button",
      sub_type: "quick_reply",
      index,
      parameters: [{ type: "payload", payload: value }],
    };
  if (input === "thumbnail" && value.trim())
    return {
      type: "button",
      sub_type: "CATALOG",
      index,
      parameters: [
        {
          type: "action",
          action: { thumbnail_product_retailer_id: value.trim() },
        },
      ],
    };
  if (input === "products") {
    // One untitled section; the first product is the thumbnail.
    const products = value
      .split(/[\s,]+/)
      .map((product) => product.trim())
      .filter(Boolean);
    return {
      type: "button",
      sub_type: "mpm",
      index,
      parameters: [
        {
          type: "action",
          action: {
            thumbnail_product_retailer_id: products[0] ?? "",
            sections: [
              {
                product_items: products.map((product_retailer_id) => ({
                  product_retailer_id,
                })),
              },
            ],
          },
        },
      ],
    };
  }
  return null;
}
// Meta requires a limited-time offer's expiration, in UNIX milliseconds, on every send.
export function templateOffer(template: Template) {
  const offer = template.components.find(
    (component) => component.type === "limited_time_offer",
  );
  return offer?.type === "limited_time_offer" ? offer.limited_time_offer : null;
}
function bookingComponent(index: number, appointment: Appointment) {
  return {
    type: "button",
    sub_type: "booking_status",
    index: String(index),
    parameters: [{ type: "action", action: { booking_status: appointment } }],
  };
}
type SendButton =
  | NonNullable<ReturnType<typeof buttonComponent>>
  | ReturnType<typeof bookingComponent>;
export function templateSendPayload(
  template: Template,
  to: string,
  header: string[],
  body: string[],
  buttons: string[] = [],
  offerExpiration?: number,
  catalog: {
    catalogId?: string | null;
    cards?: string[];
    booking?: Appointment;
  } = {},
) {
  const carousel = carouselComponent(
    template,
    catalog.cards ?? [],
    catalog.catalogId,
  );
  const components = [
    ...(templateOffer(template) && offerExpiration !== undefined
      ? [
          {
            type: "limited_time_offer",
            parameters: [
              {
                type: "limited_time_offer",
                limited_time_offer: { expiration_time_ms: offerExpiration },
              },
            ],
          },
        ]
      : []),
    ...(header.length
      ? [
          {
            type: "header",
            parameters: headerParameters(template, header, catalog.catalogId),
          },
        ]
      : []),
    ...(body.length
      ? [{ type: "body", parameters: parameters(template, "BODY", body) }]
      : []),
    ...templateButtons(template).flatMap<SendButton>((button, index) => {
      if (button.type === "BOOKING_STATUS" && catalog.booking)
        return [bookingComponent(index, catalog.booking)];
      const component = buttonComponent(
        button,
        index,
        buttons[index] ?? "",
        template.parameter_format,
      );
      return component ? [component] : [];
    }),
    ...(carousel ? [carousel] : []),
  ];
  return {
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to,
    type: "template",
    template: {
      name: template.name,
      language: { code: template.language },
      ...(components.length ? { components } : {}),
    },
  };
}

type Run = (path: string, method: string, body?: unknown) => Promise<boolean>;
export function TemplateSender({
  state,
  disabled,
  run,
}: {
  state: Snapshot | null;
  disabled: boolean;
  run: Run;
}) {
  const [choice, setSelected] = useState("");
  const templates = Object.values(state?.data.templates ?? {});
  const approved = templates.filter(
    (template) => template.status === "APPROVED",
  );
  // A deleted choice falls back to the first approved template; one that still exists
  // but lost approval stays selected so the sender explains why it cannot send.
  const selected = templates.some((template) => template.id === choice)
    ? choice
    : "";
  const template = selected
    ? approved.find((template) => template.id === selected)
    : approved[0];
  return (
    // Sending is the next step once a template is approved, so open it then.
    <details className="disclosure" open={approved.length > 0}>
      <summary>Send an approved template</summary>
      <p className="muted">
        Approved templates can start a conversation outside the 24-hour window.
        They do not open a window for free-form replies.
      </p>
      <Choices
        label="Approved template"
        value={selected || template?.id || ""}
        onChange={setSelected}
        disabled={disabled}
        empty="No approved templates yet. Create one above; review runs automatically unless disabled in settings."
        missing="The selected template is no longer approved."
        choices={approved.map((template) => ({
          value: template.id,
          title: template.name,
          detail: `${template.language} · ${template.category.toLowerCase()}`,
        }))}
      />
      {template?.authentication && state ? (
        <AuthenticationSendForm
          key={template.id}
          template={template}
          state={state}
          disabled={disabled}
          run={run}
        />
      ) : template && state ? (
        <SendForm
          key={template.id}
          template={template}
          state={state}
          disabled={disabled}
          run={run}
        />
      ) : null}
    </details>
  );
}

// An authentication template takes one code, which Meta's request carries twice.
function AuthenticationSendForm({
  template,
  state,
  disabled,
  run,
}: {
  template: Template;
  state: Snapshot;
  disabled: boolean;
  run: Run;
}) {
  const [recipient, setRecipient] = useState("15551230001");
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const phone = resolvePhone(state.data.phone_numbers, phoneId);
  const registered =
    phone && state.data.phone_settings[phone.id]?.registration === "registered";
  const unavailable = disabled || !registered;
  const preview = authenticationText(template, code || "{{1}}");
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!phone) return;
    await run(
      `/v26.0/${phone.id}/messages`,
      "POST",
      authenticationSendPayload(template, recipient, code),
    );
  }
  return (
    <Form onSubmit={(event) => void submit(event)}>
      <div className="send-fields">
        <label>
          Template recipient
          <input
            inputMode="tel"
            required
            maxLength={16}
            value={recipient}
            onChange={(event) => setRecipient(event.target.value)}
            disabled={unavailable}
          />
        </label>
        <PhonePicker
          label="Sending business number"
          phones={Object.values(state.data.phone_numbers)}
          value={phoneId ?? phone?.id}
          onChange={setPhoneId}
          disabled={disabled}
        />
        <label>
          One-time password
          <input
            required
            maxLength={15}
            value={code}
            onChange={(event) => setCode(event.target.value)}
            disabled={unavailable}
          />
        </label>
      </div>
      {preview && (
        <div className="template-preview" aria-label="Template send preview">
          <p>{preview.body}</p>
          {preview.footer && <small>{preview.footer}</small>}
          <ul className="template-preview-buttons">
            <li>{preview.button}</li>
          </ul>
        </div>
      )}
      {!registered && (
        <p className="muted">Register a business number before sending.</p>
      )}
      <Button variant="primary" disabled={unavailable || !code.trim()}>
        Send template message
      </Button>
    </Form>
  );
}

function SendForm({
  template,
  state,
  disabled,
  run,
}: {
  template: Template;
  state: Snapshot;
  disabled: boolean;
  run: Run;
}) {
  const [recipient, setRecipient] = useState("15551230001");
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [headerValues, setHeaderValues] = useState<string[]>([]);
  const [bodyValues, setBodyValues] = useState<string[]>([]);
  const [buttonValues, setButtonValues] = useState<string[]>([]);
  const [offerEnds, setOfferEnds] = useState("");
  const [cardValues, setCardValues] = useState<string[]>([]);
  const [appointmentDraft, setAppointmentDraft] = useState({
    ...emptyAppointment,
  });
  const booking = bookingButton(template);
  const appointment = booking
    ? appointmentValues(appointmentDraft, booking)
    : null;
  const offer = templateOffer(template);
  const catalogId = state.data.wabas[template.waba_id]?.catalog_id;
  const cards = cardFields(template);
  const offerExpiration = offerEnds ? new Date(offerEnds).getTime() : undefined;
  const buttons = templateButtons(template);
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  const footer = template.components.find(
    (component) => component.type === "FOOTER",
  );
  const format = template.parameter_format;
  const headerLabels = headerInputs(template);
  const bodyNames = templateVariables(componentText(template, "BODY"), format);
  const headerCount = headerLabels.length;
  const bodyCount = bodyNames.length;
  const ownedPhones = Object.fromEntries(
    Object.entries(state.data.phone_numbers).filter(
      ([, phone]) => phone.waba_id === template.waba_id,
    ),
  );
  const phone = resolvePhone(ownedPhones, phoneId);
  const headerParams = Array.from(
    { length: headerCount },
    (_, index) => headerValues[index] ?? "",
  );
  const bodyParams = Array.from(
    { length: bodyCount },
    (_, index) => bodyValues[index] ?? "",
  );
  const registered =
    phone && state.data.phone_settings[phone.id]?.registration === "registered";
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!phone || (booking && !appointment)) return;
    await run(
      `/v26.0/${phone.id}/messages`,
      "POST",
      templateSendPayload(
        template,
        recipient,
        headerParams,
        bodyParams,
        buttonValues,
        offerExpiration,
        {
          catalogId,
          cards: cardValues,
          ...(appointment ? { booking: appointment } : {}),
        },
      ),
    );
  }
  const unavailable = disabled || !registered;
  return (
    <Form onSubmit={(event) => void submit(event)}>
      <div className="send-fields">
        <label>
          Template recipient
          <input
            inputMode="tel"
            required
            maxLength={16}
            value={recipient}
            onChange={(event) => setRecipient(event.target.value)}
            disabled={unavailable}
          />
        </label>
        <PhonePicker
          label="Sending business number"
          phones={Object.values(ownedPhones)}
          value={phoneId ?? phone?.id}
          onChange={setPhoneId}
          disabled={disabled}
        />
        {booking && (
          <BookingFields
            value={appointmentDraft}
            button={booking}
            disabled={unavailable}
            change={setAppointmentDraft}
          />
        )}
        {headerParams.map((value, index) => (
          <label key={`h${index}`}>
            {headerLabels[index]}
            <input
              required={!headerLabels[index]?.endsWith("(optional)")}
              maxLength={2048}
              value={value}
              onChange={(event) =>
                setHeaderValues((values) => {
                  const updated = [...values];
                  updated[index] = event.target.value;
                  return updated;
                })
              }
              disabled={unavailable}
            />
          </label>
        ))}
        {bodyParams.map((value, index) => (
          <label key={`b${index}`}>
            Body variable {format === "NAMED" ? bodyNames[index] : index + 1}
            <input
              required
              maxLength={1024}
              value={value}
              onChange={(event) =>
                setBodyValues((values) => {
                  const updated = [...values];
                  updated[index] = event.target.value;
                  return updated;
                })
              }
              disabled={unavailable}
            />
          </label>
        ))}
        {offer && (
          <label>
            Offer code expires
            <input
              type="datetime-local"
              required
              value={offerEnds}
              onChange={(event) => setOfferEnds(event.target.value)}
              disabled={unavailable}
            />
          </label>
        )}
        {buttons.map((button, index) => {
          const input = buttonInput(button, format);
          if (!input) return null;
          const label =
            button.type === "COPY_CODE"
              ? "Coupon code to copy"
              : input === "url"
                ? `URL variable for “${buttonLabel(button)}”`
                : input === "thumbnail"
                  ? "Optional thumbnail product retailer ID"
                  : input === "products"
                    ? "Product retailer IDs, comma-separated (up to 30)"
                    : `Optional payload for “${buttonLabel(button)}”`;
          return (
            <label key={`button${index}`}>
              {label}
              <input
                required={input !== "payload" && input !== "thumbnail"}
                maxLength={input === "coupon" ? (offer ? 15 : 20) : 1024}
                placeholder={
                  input === "payload"
                    ? "Defaults to the button label"
                    : input === "thumbnail"
                      ? "Defaults to the catalog's first product"
                      : undefined
                }
                value={buttonValues[index] ?? ""}
                onChange={(event) =>
                  setButtonValues((values) => {
                    const updated = [...values];
                    updated[index] = event.target.value;
                    return updated;
                  })
                }
                disabled={unavailable}
              />
            </label>
          );
        })}
        {cards.map((field, index) => (
          <label key={`card${index}`}>
            {field.label}
            <input
              required={field.required}
              maxLength={2048}
              value={cardValues[index] ?? ""}
              onChange={(event) =>
                setCardValues((values) => {
                  const updated = [...values];
                  updated[index] = event.target.value;
                  return updated;
                })
              }
              disabled={unavailable}
            />
          </label>
        ))}
      </div>
      <div className="template-preview" aria-label="Template send preview">
        {header?.type === "HEADER" &&
          (header.format === "TEXT" ? (
            <strong>
              {templatePreview(header.text ?? "", headerParams, format)}
            </strong>
          ) : (
            <strong>{header.format.toLowerCase()} header</strong>
          ))}
        {offer && <strong>{offer.text}</strong>}
        <p>{templatePreview(body?.text ?? "", bodyParams, format)}</p>
        {footer && <small>{footer.text}</small>}
        {templateCards(template).length > 0 && (
          <small>{templateCards(template).length} carousel cards defined</small>
        )}
        {buttons.length > 0 && (
          <ul className="template-preview-buttons">
            {buttons.map((button, index) => (
              <li key={index}>{buttonLabel(button)}</li>
            ))}
          </ul>
        )}
      </div>
      {!registered && (
        <p className="muted">Register a business number before sending.</p>
      )}
      <Button
        variant="primary"
        disabled={
          unavailable ||
          (!!booking && !appointment) ||
          headerParams.some(
            (value, index) =>
              !value.trim() && !headerLabels[index]?.endsWith("(optional)"),
          ) ||
          bodyParams.some((value) => !value.trim()) ||
          (offer !== null && offerExpiration === undefined) ||
          buttons.some(
            (button, index) =>
              ["url", "coupon", "products"].includes(
                buttonInput(button, format) ?? "",
              ) && !buttonValues[index]?.trim(),
          ) ||
          cards.some(
            (field, index) => field.required && !cardValues[index]?.trim(),
          )
        }
      >
        Send template message
      </Button>
    </Form>
  );
}
