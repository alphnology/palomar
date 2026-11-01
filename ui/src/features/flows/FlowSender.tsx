import { useState } from "react";
import type { Flow, Snapshot } from "../../protocol";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button } from "../../components/ui/Primitives";
import { readDefinition } from "./runtime";
export function FlowSender({
  flow,
  asset,
  state,
  disabled,
  send,
}: {
  flow: Flow;
  asset: string | null;
  state: Snapshot;
  disabled: boolean;
  send: (phone: string, payload: unknown) => Promise<boolean>;
}) {
  const [phoneId, setPhone] = useState<string | null>(null),
    [to, setTo] = useState("15551230001"),
    [body, setBody] = useState("Please complete this form."),
    [cta, setCta] = useState("Open form"),
    [token, setToken] = useState(""),
    [screenId, setScreen] = useState(""),
    [data, setData] = useState("{}");
  const [error, setError] = useState<string | null>(null);
  const phone = resolvePhone(state.data.phone_numbers, phoneId);
  let screens: string[] = [];
  let problem: string | null = null;
  try {
    screens = readDefinition(asset ?? "").screens.map((s) => s.id);
  } catch (error) {
    problem =
      error instanceof Error ? error.message : "Saved definition is not ready.";
  }
  const screen = screens.includes(screenId) ? screenId : (screens[0] ?? "");
  const locked =
    disabled ||
    !phone ||
    state.data.phone_settings[phone.id]?.registration !== "registered" ||
    flow.status === "DEPRECATED" ||
    !!problem;
  return (
    <section className="panel">
      <h2>Send this Flow</h2>
      <p className="muted">
        Sends the saved definition. Drafts use test mode; published Flows use
        published mode. Your simulated user must have an open service window
        when window enforcement is enabled.
      </p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          setError(null);
          try {
            const values: unknown = JSON.parse(data);
            if (!values || typeof values !== "object" || Array.isArray(values))
              throw new Error("Initial screen data must be a JSON object.");
            if (phone)
              void send(phone.id, {
                messaging_product: "whatsapp",
                to,
                type: "interactive",
                interactive: {
                  type: "flow",
                  body: { text: body },
                  action: {
                    name: "flow",
                    parameters: {
                      flow_message_version: "3",
                      mode: flow.status === "DRAFT" ? "draft" : "published",
                      flow_id: flow.id,
                      flow_cta: cta,
                      ...(token ? { flow_token: token } : {}),
                      flow_action: "navigate",
                      flow_action_payload: { screen, data: values },
                    },
                  },
                },
              });
          } catch (error) {
            setError(
              error instanceof Error ? error.message : "Could not send Flow.",
            );
          }
        }}
      >
        <div className="send-fields">
          <PhonePicker
            label="Flow sending number"
            phones={Object.values(state.data.phone_numbers)}
            value={phoneId ?? phone?.id}
            onChange={setPhone}
            disabled={disabled}
          />
          <label>
            Flow recipient
            <input
              required
              inputMode="tel"
              maxLength={16}
              value={to}
              disabled={locked}
              onChange={(e) => setTo(e.target.value)}
            />
          </label>
          <label>
            Flow button text
            <input
              required
              maxLength={20}
              value={cta}
              disabled={locked}
              onChange={(e) => setCta(e.target.value)}
            />
          </label>
          <label>
            Flow token (optional)
            <input
              maxLength={256}
              value={token}
              disabled={locked}
              onChange={(e) => setToken(e.target.value)}
            />
          </label>
          <label>
            Initial Flow screen
            <select
              value={screen}
              disabled={locked}
              onChange={(e) => setScreen(e.target.value)}
            >
              {screens.map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </select>
          </label>
        </div>
        <label>
          Flow message body
          <textarea
            required
            maxLength={1024}
            value={body}
            disabled={locked}
            onChange={(e) => setBody(e.target.value)}
          />
        </label>
        <label>
          Initial screen data (JSON)
          <textarea
            className="flow-json"
            rows={3}
            maxLength={8192}
            value={data}
            disabled={locked}
            onChange={(e) => setData(e.target.value)}
          />
        </label>
        <Button disabled={locked}>Send Flow message</Button>
      </form>
      {problem && <p className="notice">{problem}</p>}
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
