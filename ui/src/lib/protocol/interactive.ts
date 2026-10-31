export interface Choice {
  id: string;
  title: string;
  description?: string;
}
// Meta documents a public link for CTA URL media headers; SDKs also send an uploaded id.
export interface HeaderMedia {
  id?: string;
  link?: string;
}
export type InteractiveHeader =
  | { type: "text"; text: string }
  | { type: "image"; image: HeaderMedia }
  | { type: "video"; video: HeaderMedia }
  | { type: "document"; document: HeaderMedia };
export interface Interactive {
  type: "button" | "list" | "cta_url" | "location_request_message";
  body: { text: string };
  header?: InteractiveHeader;
  footer?: { text: string };
  action:
    | { buttons: { type: "reply"; reply: Choice }[] }
    | { button: string; sections: { title?: string | null; rows: Choice[] }[] }
    | { name: "cta_url"; parameters: { display_text: string; url: string } }
    | { name: "send_location" };
}
export type InteractiveReply =
  | { type: "button_reply"; button_reply: Choice }
  | { type: "list_reply"; list_reply: Choice };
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
  if (type !== "cta_url" || !["image", "video", "document"].includes(kind))
    return false;
  const media = value[kind];
  return (
    record(media) &&
    (media.id === undefined || typeof media.id === "string") &&
    (media.link === undefined || typeof media.link === "string")
  );
}
export function isInteractive(value: unknown): value is Interactive {
  if (
    !record(value) ||
    !record(value.body) ||
    typeof value.body.text !== "string" ||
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
  if (value.type === "location_request_message")
    return value.action.name === "send_location" && value.header === undefined;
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
      (value.type === "list_reply" && choice(value.list_reply)))
  );
}
