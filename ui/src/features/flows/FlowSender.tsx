import { useState } from "react";
import type { Flow, Snapshot } from "../../protocol";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button } from "../../components/ui/Primitives";
import { isEntry, readDefinition } from "./runtime";
import { Form } from "../../components/ui/Form";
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
    [data, setData] = useState("");
  const [error, setError] = useState<string | null>(null);
  const phone = resolvePhone(state.data.phone_numbers, phoneId);
  const endpoint = !!flow.endpoint_uri;
  let screens: string[] = [];
  let problem: string | null = null;
  try {
    const definition = readDefinition(asset ?? "");
    if (!!definition.data_api_version !== endpoint)
      throw new Error(
        "Endpoint URLs require a data API 3.0 definition; static forms must omit both.",
      );
    // Meta: the first screen "needs to be an entry screen".
    screens = definition.screens
      .map((s) => s.id)
      .filter((id) => isEntry(definition, id));
  } catch (error) {
    problem =
      error instanceof Error ? error.message : "Saved definition is not ready.";
  }
  const [opening, setOpening] = useState<"data_exchange" | "navigate">(
    "data_exchange",
  );
  const init = endpoint && opening === "data_exchange";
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
      <Form
        onSubmit={(e) => {
          e.preventDefault();
          setError(null);
          try {
            // Meta's data is optional but must be a non-empty object when sent.
            const values: unknown =
              init || !data.trim() ? undefined : JSON.parse(data);
            if (
              values !== undefined &&
              (!values ||
                typeof values !== "object" ||
                Array.isArray(values) ||
                Object.keys(values).length === 0)
            )
              throw new Error(
                "Initial screen data must be a non-empty JSON object, or left blank.",
              );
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
                      flow_action: init ? "data_exchange" : "navigate",
                      ...(!init
                        ? {
                            flow_action_payload: {
                              screen,
                              ...(values === undefined ? {} : { data: values }),
                            },
                          }
                        : {}),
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
              maxLength={30}
              value={cta}
              disabled={locked}
              onChange={(e) => setCta(e.target.value)}
            />
          </label>
          <label>
            {endpoint ? "Flow token (required)" : "Flow token (optional)"}
            <input
              maxLength={256}
              required={endpoint}
              value={token}
              disabled={locked}
              onChange={(e) => setToken(e.target.value)}
            />
          </label>
          {endpoint && (
            <label>
              Flow opening action
              <select
                disabled={locked}
                value={opening}
                onChange={(e) =>
                  setOpening(e.target.value as "data_exchange" | "navigate")
                }
              >
                <option value="data_exchange">Load from endpoint (INIT)</option>
                <option value="navigate">Open a saved screen</option>
              </select>
            </label>
          )}
          <label>
            Initial Flow screen
            <select
              value={screen}
              disabled={locked || init}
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
          Initial screen data (JSON, optional)
          <textarea
            className="flow-json"
            rows={3}
            maxLength={8192}
            value={data}
            disabled={locked || init}
            onChange={(e) => setData(e.target.value)}
          />
        </label>
        <Button disabled={locked}>Send Flow message</Button>
      </Form>
      {problem && <p className="notice">{problem}</p>}
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
