export interface Choice {
  id: string;
  title: string;
  description?: string;
}
// Meta documents an uploaded id or a link for media headers.
export interface HeaderMedia {
  id?: string;
  link?: string;
}
export type InteractiveHeader =
  | { type: "text"; text: string }
  | { type: "image"; image: HeaderMedia }
  | { type: "video"; video: HeaderMedia }
  | { type: "document"; document: HeaderMedia };
/** Meta's address form fields (India only). */
export type AddressValues = Record<string, string>;
export interface AddressParameters {
  country: string;
  values?: AddressValues;
  saved_addresses?: { id: string; value: AddressValues }[];
  validation_errors?: AddressValues;
}
export interface VoiceCallParameters {
  display_text?: string;
  ttl_minutes?: number;
  payload?: string;
}
export type CarouselCard =
  | {
      card_index: number;
      type: "cta_url";
      header:
        | { type: "image"; image: HeaderMedia }
        | { type: "video"; video: HeaderMedia };
      body?: { text: string };
      action:
        | { name: "cta_url"; parameters: { display_text: string; url: string } }
        | { buttons: { type: "quick_reply"; quick_reply: Choice }[] };
    }
  | {
      card_index: number;
      type: "product";
      action: { product_retailer_id: string; catalog_id: string };
    };
export interface Interactive {
  type:
    | "button"
    | "list"
    | "cta_url"
    | "location_request_message"
    | "call_permission_request"
    | "voice_call"
    | "address_message"
    | "request_contact_info"
    | "carousel"
    | "product"
    | "product_list"
    | "catalog_message";
  /** Optional only for `call_permission_request` and `product`. */
  body?: { text: string };
  header?: InteractiveHeader;
  footer?: { text: string };
  action:
    | { buttons: { type: "reply"; reply: Choice }[] }
    | { button: string; sections: { title?: string | null; rows: Choice[] }[] }
    | { name: "cta_url"; parameters: { display_text: string; url: string } }
    | { name: "send_location" }
    | { name: "call_permission_request" }
    | { name: "voice_call"; parameters?: VoiceCallParameters }
    | { name: "address_message"; parameters: AddressParameters }
    | { name: "request_contact_info" }
    | { cards: CarouselCard[] }
    | { catalog_id: string; product_retailer_id: string }
    | {
        catalog_id: string;
        sections: {
          title?: string;
          product_items: { product_retailer_id: string }[];
        }[];
      }
    | {
        name: "catalog_message";
        parameters?: { thumbnail_product_retailer_id: string };
      };
}
/** `call_permission_reply`; Palomar adds the expiry and source. */
export interface PermissionReply {
  response: "accept" | "reject";
  is_permanent?: boolean;
  expiration_timestamp?: string;
  response_source?: "user_action" | "automatic";
}
export type InteractiveReply =
  | { type: "button_reply"; button_reply: Choice }
  | { type: "list_reply"; list_reply: Choice }
  | { type: "call_permission_reply"; call_permission_reply: PermissionReply };
function record(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}
function choice(value: unknown): value is Choice {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.title === "string" &&
    (value.description === undefined || typeof value.description === "string")
  );
}
function header(value: unknown, type: unknown): boolean {
  if (!record(value)) return false;
  if (value.type === "text") return typeof value.text === "string";
  const kind = String(value.type);
  // Reply buttons and CTA URL messages take a media header; lists take text only.
  if (
    (type !== "cta_url" && type !== "button") ||
    !["image", "video", "document"].includes(kind)
  )
    return false;
  const media = value[kind];
  return (
    record(media) &&
    (media.id === undefined || typeof media.id === "string") &&
    (media.link === undefined || typeof media.link === "string")
  );
}
const stringMap = (value: unknown) =>
  record(value) &&
  Object.values(value).every((field) => typeof field === "string");
function optional(value: unknown, type: "string" | "number") {
  return value === undefined || typeof value === type;
}
function addressParameters(value: unknown): boolean {
  return (
    record(value) &&
    typeof value.country === "string" &&
    (value.values === undefined || stringMap(value.values)) &&
    (value.validation_errors === undefined ||
      stringMap(value.validation_errors)) &&
    (value.saved_addresses === undefined ||
      (Array.isArray(value.saved_addresses) &&
        value.saved_addresses.every(
          (saved) =>
            record(saved) &&
            typeof saved.id === "string" &&
            stringMap(saved.value),
        )))
  );
}
function card(value: unknown): boolean {
  if (
    !record(value) ||
    typeof value.card_index !== "number" ||
    !record(value.action)
  )
    return false;
  const action = value.action;
  if (value.type === "product")
    return (
      typeof action.product_retailer_id === "string" &&
      typeof action.catalog_id === "string"
    );
  if (value.type !== "cta_url" || !record(value.header)) return false;
  const kind = value.header.type;
  const media = kind === "image" || kind === "video" ? value.header[kind] : 0;
  return (
    record(media) &&
    optional(media.link, "string") &&
    (value.body === undefined ||
      (record(value.body) && typeof value.body.text === "string")) &&
    ((action.name === "cta_url" &&
      record(action.parameters) &&
      typeof action.parameters.display_text === "string" &&
      typeof action.parameters.url === "string") ||
      (Array.isArray(action.buttons) &&
        action.buttons.every(
          (button) =>
            record(button) &&
            button.type === "quick_reply" &&
            choice(button.quick_reply),
        )))
  );
}
export function isInteractive(value: unknown): value is Interactive {
  if (
    !record(value) ||
    (value.body === undefined
      ? value.type !== "call_permission_request" && value.type !== "product"
      : !record(value.body) || typeof value.body.text !== "string") ||
    !record(value.action) ||
    (value.header !== undefined && !header(value.header, value.type)) ||
    (value.footer !== undefined &&
      (!record(value.footer) || typeof value.footer.text !== "string"))
  )
    return false;
  if (value.type === "cta_url")
    return (
      value.action.name === "cta_url" &&
      record(value.action.parameters) &&
      typeof value.action.parameters.display_text === "string" &&
      typeof value.action.parameters.url === "string"
    );
  if (value.type === "call_permission_request")
    return (
      value.action.name === "call_permission_request" &&
      value.header === undefined &&
      value.footer === undefined
    );
  if (value.type === "location_request_message")
    return value.action.name === "send_location" && value.header === undefined;
  if (value.type === "voice_call")
    return (
      value.action.name === "voice_call" &&
      (value.action.parameters === undefined ||
        (record(value.action.parameters) &&
          optional(value.action.parameters.display_text, "string") &&
          optional(value.action.parameters.ttl_minutes, "number") &&
          optional(value.action.parameters.payload, "string")))
    );
  if (value.type === "address_message")
    return (
      value.action.name === "address_message" &&
      addressParameters(value.action.parameters)
    );
  if (value.type === "request_contact_info")
    return value.action.name === "request_contact_info";
  if (value.type === "product")
    return (
      typeof value.action.catalog_id === "string" &&
      typeof value.action.product_retailer_id === "string"
    );
  if (value.type === "product_list")
    return (
      typeof value.action.catalog_id === "string" &&
      Array.isArray(value.action.sections) &&
      value.action.sections.every(
        (section) =>
          record(section) &&
          optional(section.title, "string") &&
          Array.isArray(section.product_items) &&
          section.product_items.every(
            (item) =>
              record(item) && typeof item.product_retailer_id === "string",
          ),
      )
    );
  if (value.type === "catalog_message")
    return (
      value.action.name === "catalog_message" &&
      (value.action.parameters === undefined ||
        (record(value.action.parameters) &&
          typeof value.action.parameters.thumbnail_product_retailer_id ===
            "string"))
    );
  if (value.type === "carousel")
    return (
      Array.isArray(value.action.cards) &&
      value.action.cards.length >= 2 &&
      value.action.cards.every(card)
    );
  if (value.type === "button")
    return (
      Array.isArray(value.action.buttons) &&
      value.action.buttons.length >= 1 &&
      value.action.buttons.length <= 3 &&
      value.action.buttons.every(
        (button) =>
          record(button) && button.type === "reply" && choice(button.reply),
      )
    );
  return (
    value.type === "list" &&
    typeof value.action.button === "string" &&
    Array.isArray(value.action.sections) &&
    value.action.sections.length >= 1 &&
    value.action.sections.length <= 10 &&
    value.action.sections.every(
      (section) =>
        record(section) &&
        (section.title === undefined ||
          section.title === null ||
          typeof section.title === "string") &&
        Array.isArray(section.rows) &&
        section.rows.length >= 1 &&
        section.rows.every(choice),
    )
  );
}
export function isInteractiveReply(value: unknown): value is InteractiveReply {
  return (
    record(value) &&
    ((value.type === "button_reply" && choice(value.button_reply)) ||
      (value.type === "list_reply" && choice(value.list_reply)) ||
      (value.type === "call_permission_reply" &&
        permissionReply(value.call_permission_reply)))
  );
}
function permissionReply(value: unknown): value is PermissionReply {
  return (
    record(value) &&
    (value.response === "accept" || value.response === "reject") &&
    (value.is_permanent === undefined ||
      typeof value.is_permanent === "boolean") &&
    (value.expiration_timestamp === undefined ||
      typeof value.expiration_timestamp === "string") &&
    (value.response_source === undefined ||
      value.response_source === "user_action" ||
      value.response_source === "automatic")
  );
}
