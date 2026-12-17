import { Button } from "../../components/ui/Primitives";
import type { TemplateButton } from "../../lib/protocol";

type Kind = TemplateButton["type"];
const blank: Record<Kind, TemplateButton> = {
  BOOKING_STATUS: { type: "BOOKING_STATUS" },
  QUICK_REPLY: { type: "QUICK_REPLY", text: "" },
  URL: { type: "URL", text: "", url: "" },
  PHONE_NUMBER: { type: "PHONE_NUMBER", text: "", phone_number: "" },
  COPY_CODE: { type: "COPY_CODE", example: "" },
  FLOW: { type: "FLOW", text: "", flow_id: "" },
  // Meta's default label.
  VOICE_CALL: { type: "VOICE_CALL", text: "Call Now" },
  REQUEST_CONTACT_INFO: { type: "REQUEST_CONTACT_INFO" },
  // Meta's example labels; the button must be the template's only one.
  CATALOG: { type: "CATALOG", text: "View catalog" },
  MPM: { type: "MPM", text: "View items" },
  SPM: { type: "SPM", text: "View" },
};
const names: Record<Kind, string> = {
  BOOKING_STATUS: "View details (booking appointment)",
  QUICK_REPLY: "Quick reply",
  URL: "Website link",
  PHONE_NUMBER: "Phone number",
  COPY_CODE: "Copy code",
  FLOW: "Flow",
  VOICE_CALL: "WhatsApp call",
  REQUEST_CONTACT_INFO: "Share phone number",
  CATALOG: "View catalog",
  MPM: "View products (multi-product)",
  SPM: "View product (needs a product header)",
};

// Meta's limits are checked by the server; the inputs bound their own lengths.
export function ButtonsEditor({
  buttons,
  disabled,
  change,
}: {
  buttons: TemplateButton[];
  disabled: boolean;
  change: (buttons: TemplateButton[]) => void;
}) {
  const update = (index: number, button: TemplateButton) =>
    change(buttons.map((current, at) => (at === index ? button : current)));
  return (
    <fieldset className="template-buttons-editor">
      <legend>Buttons (optional, up to 10)</legend>
      {buttons.map((button, index) => (
        <div className="send-fields" key={index}>
          <label>
            Button {index + 1} type
            <select
              value={button.type}
              disabled={disabled}
              onChange={(event) =>
                update(index, blank[event.target.value as Kind])
              }
            >
              {Object.entries(names).map(([kind, name]) => (
                <option key={kind} value={kind}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          {"text" in button && (
            <label>
              Button {index + 1} label
              <input
                required
                maxLength={button.type === "VOICE_CALL" ? 20 : 25}
                value={button.text ?? ""}
                disabled={disabled}
                onChange={(event) =>
                  update(index, { ...button, text: event.target.value })
                }
              />
            </label>
          )}
          {button.type === "URL" && (
            <>
              <label>
                Button {index + 1} URL (one variable allowed at the end)
                <input
                  required
                  type="text"
                  inputMode="url"
                  maxLength={2000}
                  value={button.url}
                  disabled={disabled}
                  onChange={(event) =>
                    update(index, { ...button, url: event.target.value })
                  }
                />
              </label>
              <label>
                Button {index + 1} URL variable example
                <input
                  maxLength={2000}
                  value={button.example?.[0] ?? ""}
                  disabled={disabled}
                  onChange={(event) => {
                    const { example: _, ...rest } = button;
                    update(
                      index,
                      event.target.value
                        ? { ...rest, example: [event.target.value] }
                        : rest,
                    );
                  }}
                />
              </label>
            </>
          )}
          {button.type === "PHONE_NUMBER" && (
            <label>
              Button {index + 1} phone number
              <input
                required
                inputMode="tel"
                maxLength={20}
                value={button.phone_number}
                disabled={disabled}
                onChange={(event) =>
                  update(index, { ...button, phone_number: event.target.value })
                }
              />
            </label>
          )}
          {button.type === "FLOW" && (
            <label>
              Button {index + 1} published Flow ID
              <input
                required
                inputMode="numeric"
                maxLength={64}
                value={button.flow_id}
                disabled={disabled}
                onChange={(event) =>
                  update(index, { ...button, flow_id: event.target.value })
                }
              />
            </label>
          )}
          {button.type === "VOICE_CALL" && (
            <label>
              Button {index + 1} lifetime in minutes (optional, 1440 to 43200)
              <input
                type="number"
                min={1440}
                max={43200}
                value={button.ttl_minutes ?? ""}
                disabled={disabled}
                onChange={(event) => {
                  const { ttl_minutes: _, ...rest } = button;
                  update(
                    index,
                    event.target.value
                      ? { ...rest, ttl_minutes: Number(event.target.value) }
                      : rest,
                  );
                }}
              />
            </label>
          )}
          {button.type === "COPY_CODE" && (
            <label>
              Button {index + 1} example code
              <input
                required
                maxLength={20}
                value={button.example}
                disabled={disabled}
                onChange={(event) =>
                  update(index, { ...button, example: event.target.value })
                }
              />
            </label>
          )}
          <Button
            type="button"
            disabled={disabled}
            onClick={() => change(buttons.filter((_, at) => at !== index))}
          >
            Remove button {index + 1}
          </Button>
        </div>
      ))}
      <Button
        type="button"
        disabled={disabled || buttons.length >= 10}
        onClick={() => change([...buttons, blank.QUICK_REPLY])}
      >
        Add button
      </Button>
    </fieldset>
  );
}
