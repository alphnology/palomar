import { resultId } from "../../lib/api/messages";
import type { SendTarget } from "./QuickSend";
import { Button, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { InteractiveComposer } from "./InteractiveMessage";
import { useState } from "react";
import type { Message, Snapshot } from "../../protocol";
import { controlRequest } from "../../lib/api/client";
import { Form } from "../../components/ui/Form";

/** Turns a Flow's `response_json` into readable rows, leaving out its token. */
export function flowAnswers(responseJson: string): [string, string][] | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(responseJson);
  } catch {
    return null;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed))
    return null;
  const text = (value: unknown): string =>
    typeof value === "boolean"
      ? value
        ? "Yes"
        : "No"
      : Array.isArray(value)
        ? value.map(text).join(", ")
        : typeof value === "object" && value !== null
          ? JSON.stringify(value)
          : String(value);
  return Object.entries(parsed)
    .filter(([key]) => key !== "flow_token")
    .map(([key, value]) => [
      key.replace(/_/g, " ").replace(/^./, (first) => first.toUpperCase()),
      text(value),
    ]);
}

/** A completed Flow reads like WhatsApp's: "Response sent", the Flow, and the answers. */
function FlowResponse({
  responseJson,
  flowName,
}: {
  responseJson: string;
  flowName?: string;
}) {
  const answers = flowAnswers(responseJson);
  return (
    <div className="flow-response">
      <p className="flow-response-title">
        <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
          <path
            d="M3 8.5 6.5 12 13 4.5"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        Response sent
      </p>
      {flowName && <small className="flow-response-name">{flowName}</small>}
      <details>
        <summary>View response</summary>
        {answers && answers.length > 0 ? (
          <dl>
            {answers.map(([label, value]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        ) : answers ? (
          <p>No answers were sent.</p>
        ) : (
          <pre>{responseJson}</pre>
        )}
      </details>
    </div>
  );
}

export function StructuredDetails({
  message,
  parent,
}: {
  message: Message;
  /** The message this one replies to; a Flow response names its Flow from it. */
  parent?: Message;
}) {
  if (message.rich?.type === "nfm_reply")
    return (
      <FlowResponse
        responseJson={message.rich.data.response_json}
        flowName={parent?.flow?.name}
      />
    );
  if (message.rich?.type === "location")
    return (
      <small>
        Location · {message.rich.data.latitude}, {message.rich.data.longitude}
      </small>
    );
  if (message.rich?.type === "contact_share")
    return <small>Shared phone number · +{message.rich.data.wa_id}</small>;
  if (message.rich?.type !== "contacts") return null;
  return (
    <div>
      {message.rich.data.map((contact, index) => (
        <details key={index}>
          <summary>{contact.name.formatted_name}</summary>
          {contact.phones?.map((phone, index) => (
            <p key={index}>
              {phone.phone ?? phone.wa_id}
              {phone.type ? ` (${phone.type})` : ""}
            </p>
          ))}
          {contact.emails?.map((email, index) => (
            <p key={index}>{email.email}</p>
          ))}
          {contact.addresses?.map((address, index) => (
            <p key={index}>{Object.values(address).join(", ")}</p>
          ))}
          {contact.org && <p>{Object.values(contact.org).join(" · ")}</p>}
          {contact.birthday && <p>Birthday: {contact.birthday}</p>}
          {contact.urls?.map((url, index) => (
            <p key={index}>{url.url}</p>
          ))}
        </details>
      ))}
    </div>
  );
}

export function StructuredComposer({
  disabled,
  send,
}: {
  disabled: boolean;
  send: (body: object) => Promise<unknown>;
}) {
  const [kind, setKind] = useState("location");
  const [latitude, setLatitude] = useState(0);
  const [longitude, setLongitude] = useState(0);
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const [number, setNumber] = useState("");
  return (
    <details className="quick-send disclosure">
      <summary>Send a location or contact</summary>
      <Form
        onSubmit={(event) => {
          event.preventDefault();
          void send(
            kind === "location"
              ? {
                  type: kind,
                  location: {
                    latitude,
                    longitude,
                    ...(name ? { name } : {}),
                    ...(address ? { address } : {}),
                  },
                }
              : {
                  type: kind,
                  contacts: [
                    {
                      name: { formatted_name: name, first_name: name },
                      phones: [{ phone: number, type: "CELL" }],
                    },
                  ],
                },
          );
        }}
      >
        <label>
          Structured message type
          <select
            value={kind}
            onChange={(event) => {
              setKind(event.target.value);
              setName("");
            }}
            disabled={disabled}
          >
            <option value="location">Location</option>
            <option value="contacts">Contact card</option>
          </select>
        </label>
        <label>
          {kind === "location" ? "Location name (optional)" : "Contact name"}
          <input
            required={kind === "contacts"}
            maxLength={256}
            value={name}
            onChange={(event) => setName(event.target.value)}
            disabled={disabled}
          />
        </label>
        {kind === "location" ? (
          <>
            <label>
              Latitude
              <input
                type="number"
                min={-90}
                max={90}
                step="any"
                required
                value={latitude}
                onChange={(event) => setLatitude(event.target.valueAsNumber)}
                disabled={disabled}
              />
            </label>
            <label>
              Longitude
              <input
                type="number"
                min={-180}
                max={180}
                step="any"
                required
                value={longitude}
                onChange={(event) => setLongitude(event.target.valueAsNumber)}
                disabled={disabled}
              />
            </label>
            <label>
              Location address (optional)
              <input
                maxLength={1000}
                value={address}
                onChange={(event) => setAddress(event.target.value)}
                disabled={disabled}
              />
            </label>
          </>
        ) : (
          <label>
            Contact phone
            <input
              type="tel"
              required
              maxLength={256}
              value={number}
              onChange={(event) => setNumber(event.target.value)}
              disabled={disabled}
            />
          </label>
        )}
        <Button disabled={disabled}>
          Send {kind === "location" ? "location" : "contact card"}
        </Button>
      </Form>
    </details>
  );
}

export function StructuredPanel({
  state,
  connected,
  target: { phone, to },
}: {
  state: Snapshot | null;
  connected: boolean;
  target: SendTarget;
}) {
  const [token] = useCredential(state?.data.waba_id);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  async function send(body: object) {
    if (!phone) return;
    setBusy(true);
    setIssue(null);
    setNotice(null);
    try {
      const result = await controlRequest(
        `/v26.0/${phone.id}/messages`,
        "POST",
        {
          ...body,
          to,
          messaging_product: "whatsapp",
          access_token: token,
        },
      );
      setNotice({
        text: "Message accepted. Inspect delivery in the simulator and webhook journal.",
        id: resultId(result),
      });
    } catch (error) {
      setIssue(error instanceof Error ? error.message : "Send failed.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel quick-send">
      <h2>Buttons, lists, locations, and contacts</h2>
      <p className="muted">
        Send richer messages from the same number to the same person.
      </p>
      <InteractiveComposer
        disabled={busy || !connected || !phone}
        send={send}
      />
      <StructuredComposer disabled={busy || !connected || !phone} send={send} />
      {issue && (
        <p role="alert" className="notice error">
          {issue}
        </p>
      )}
      {notice && <ResultNotice {...notice} />}
    </section>
  );
}
