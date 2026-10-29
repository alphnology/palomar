export interface Choice {
  id: string;
  title: string;
  description?: string;
}
export interface Interactive {
  type: "button" | "list";
  body: { text: string };
  header?: { type: "text"; text: string };
  footer?: { text: string };
  action:
    | { buttons: { type: "reply"; reply: Choice }[] }
    | { button: string; sections: { title?: string | null; rows: Choice[] }[] };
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
export function isInteractive(value: unknown): value is Interactive {
  if (
    !record(value) ||
    !record(value.body) ||
    typeof value.body.text !== "string" ||
    !record(value.action) ||
    (value.header !== undefined &&
      (!record(value.header) ||
        value.header.type !== "text" ||
        typeof value.header.text !== "string")) ||
    (value.footer !== undefined &&
      (!record(value.footer) || typeof value.footer.text !== "string"))
  )
    return false;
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
