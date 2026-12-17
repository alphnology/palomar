import { resultId } from "../../lib/api/messages";
import type { SendTarget } from "./QuickSend";
import { Button, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import {
  InteractiveComposer,
  MapPreview,
  formatNumber,
} from "./InteractiveMessage";
import { useState } from "react";
import type { Location, Message, Snapshot } from "../../protocol";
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

/** A completed Flow reads like WhatsApp's: a document icon, the Flow's button text and "Response sent". */
function FlowResponse({
  responseJson,
  cta,
}: {
  responseJson: string;
  cta?: string;
}) {
  const answers = flowAnswers(responseJson);
  return (
    <div className="flow-response">
      <div className="flow-response-card">
        <span className="flow-response-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24">
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6Zm-1 7V3.5L18.5 9H13Zm-5 4h8v2H8v-2Zm0 4h8v2H8v-2Z" />
          </svg>
        </span>
        <span>
          {cta && <strong className="flow-response-name">{cta}</strong>}
          <small className="flow-response-title">Response sent</small>
        </span>
      </div>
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
  userName,
}: {
  message: Message;
  /** The message this one replies to; a Flow response names its Flow from it. */
  parent?: Message;
  /** The simulated user's profile name, for the contact card a number share draws. */
  userName?: string;
}) {
  if (message.rich?.type === "nfm_reply")
    return (
      <FlowResponse
        responseJson={message.rich.data.response_json}
        cta={parent?.flow?.cta}
      />
    );
  // WhatsApp shows a picked list row with its description under the title.
  if (
    message.rich?.type === "reply" &&
    message.rich.data.type === "list_reply" &&
    message.rich.data.list_reply.description
  )
    return (
      <small className="reply-description">
        {message.rich.data.list_reply.description}
      </small>
    );
  if (message.rich?.type === "location")
    return <LocationCard location={message.rich.data} />;
  // WhatsApp shows the shared number as the user's own contact card.
  if (message.rich?.type === "contact_share")
    return (
      <div className="wa-contact-cards">
        <ContactRow
          name={userName ?? formatNumber(message.rich.data.wa_id)}
          detail={formatNumber(message.rich.data.wa_id)}
        />
      </div>
    );
  if (message.rich?.type !== "contacts") return null;
  return (
    <div className="wa-contact-cards">
      {message.rich.data.map((contact, index) => (
        <details key={index} className="wa-contact">
          <summary>
            <ContactRow name={contact.name.formatted_name} />
          </summary>
          <dl>
            {contact.phones?.map((phone, index) => (
              <div key={`phone-${index}`}>
                <dt>{phone.type ?? "Phone"}</dt>
                <dd>{phone.phone ?? phone.wa_id}</dd>
              </div>
            ))}
            {contact.emails?.map((email, index) => (
              <div key={`email-${index}`}>
                <dt>{email.type ?? "Email"}</dt>
                <dd>{email.email}</dd>
              </div>
            ))}
            {contact.addresses?.map((address, index) => (
              <div key={`address-${index}`}>
                <dt>{address.type ?? "Address"}</dt>
                <dd>
                  {Object.entries(address)
                    .filter(([key]) => key !== "type")
                    .map(([, value]) => value)
                    .join(", ")}
                </dd>
              </div>
            ))}
            {contact.org && (
              <div>
                <dt>Work</dt>
                <dd>{Object.values(contact.org).join(" · ")}</dd>
              </div>
            )}
            {contact.birthday && (
              <div>
                <dt>Birthday</dt>
                <dd>{contact.birthday}</dd>
              </div>
            )}
            {contact.urls?.map((url, index) => (
              <div key={`url-${index}`}>
                <dt>{url.type ?? "Website"}</dt>
                <dd>{url.url}</dd>
              </div>
            ))}
          </dl>
        </details>
      ))}
    </div>
  );
}

/** WhatsApp's contact card: a round avatar with initials, then the name. */
function ContactRow({ name, detail }: { name: string; detail?: string }) {
  return (
    <span className="wa-contact-row">
      <span className="wa-contact-avatar" aria-hidden="true">
        {initials(name)}
      </span>
      <span>
        <strong>{name}</strong>
        {detail && <small>{detail}</small>}
      </span>
    </span>
  );
}

export function initials(name: string) {
  const words = name
    .trim()
    .split(/\s+/)
    .filter((word) => /\p{L}/u.test(word));
  const letters = words.length > 1 ? [words[0]!, words.at(-1)!] : words;
  return letters.map((word) => [...word][0]!.toUpperCase()).join("") || "#";
}

/** WhatsApp's location card: a map, the place name as a link, then the address. */
function LocationCard({ location }: { location: Location }) {
  const maps = `https://www.google.com/maps/search/?api=1&query=${location.latitude},${location.longitude}`;
  return (
    <div className="wa-location">
      <a href={maps} target="_blank" rel="noreferrer noopener">
        <MapPreview />
        <span className="sr-only">
          Open {location.name ?? "the location"} in Google Maps
        </span>
      </a>
      {location.name && (
        <a
          className="wa-location-name"
          href={maps}
          target="_blank"
          rel="noreferrer noopener"
        >
          {location.name}
        </a>
      )}
      {location.address && <small>{location.address}</small>}
      <small className="wa-location-coords">
        {location.latitude}, {location.longitude}
      </small>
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
