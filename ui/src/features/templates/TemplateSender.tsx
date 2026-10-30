import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, Choices } from "../../components/ui/Primitives";
import { templatePreview } from "./preview";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Snapshot, Template } from "../../protocol";

export function variableCount(text: string): number {
  return new Set(
    [...text.matchAll(/\{\{([1-9][0-9]*)\}\}/g)].map((match) => match[1]),
  ).size;
}
export function templateSendPayload(
  template: Template,
  to: string,
  header: string[],
  body: string[],
) {
  const components = [
    ...(header.length
      ? [
          {
            type: "header",
            parameters: header.map((text) => ({ type: "text", text })),
          },
        ]
      : []),
    ...(body.length
      ? [
          {
            type: "body",
            parameters: body.map((text) => ({ type: "text", text })),
          },
        ]
      : []),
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
  const [selected, setSelected] = useState("");
  const approved = Object.values(state?.data.templates ?? {}).filter(
    (template) => template.status === "APPROVED",
  );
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
      {template && state ? (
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
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  const footer = template.components.find(
    (component) => component.type === "FOOTER",
  );
  const headerCount = variableCount(header?.text ?? "");
  const bodyCount = variableCount(body?.text ?? "");
  const phone = resolvePhone(state.data.phone_numbers, phoneId);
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
    if (!phone) return;
    await run(
      `/v26.0/${phone.id}/messages`,
      "POST",
      templateSendPayload(template, recipient, headerParams, bodyParams),
    );
  }
  const unavailable = disabled || !registered;
  return (
    <form onSubmit={(event) => void submit(event)}>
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
        {headerParams.map((value, index) => (
          <label key={`h${index}`}>
            Header variable {index + 1}
            <input
              required
              maxLength={1024}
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
            Body variable {index + 1}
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
      </div>
      <div className="template-preview" aria-label="Template send preview">
        {header && (
          <strong>{templatePreview(header.text, headerParams)}</strong>
        )}
        <p>{templatePreview(body?.text ?? "", bodyParams)}</p>
        {footer && <small>{footer.text}</small>}
      </div>
      {!registered && (
        <p className="muted">Register a business number before sending.</p>
      )}
      <Button
        variant="primary"
        disabled={
          unavailable ||
          [...headerParams, ...bodyParams].some((value) => !value.trim())
        }
      >
        Send template message
      </Button>
    </form>
  );
}
