import { resultId } from "../../lib/api/messages";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { InteractiveComposer } from "./InteractiveMessage";
import { useState } from "react";
import type { Message, Snapshot } from "../../protocol";
import { controlRequest } from "../../lib/api/client";

export function StructuredDetails({ message }: { message: Message }) {
  if (message.rich?.type === "nfm_reply")
    return (
      <details className="flow-result">
        <summary>Flow response</summary>
        <pre>{message.rich.data.response_json}</pre>
      </details>
    );
  if (message.rich?.type === "location")
    return (
      <small>
        Location · {message.rich.data.latitude}, {message.rich.data.longitude}
      </small>
    );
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
      <form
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
      </form>
    </details>
  );
}

export function StructuredPanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [to, setTo] = useState("15551230001");
  const [token, setToken] = useCredential(state?.data.waba_id);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  const phone = resolvePhone(state?.data.phone_numbers ?? {}, phoneId);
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
      <h2>Locations and contacts</h2>
      <div className="form-grid">
        <PhonePicker
          label="Structured sending number"
          phones={Object.values(state?.data.phone_numbers ?? {})}
          value={phoneId ?? phone?.id}
          onChange={setPhoneId}
          disabled={busy || !connected}
        />
        <label>
          Structured recipient
          <input
            required
            value={to}
            onChange={(event) => setTo(event.target.value)}
            disabled={busy || !connected}
          />
        </label>
        <label>
          Structured access token
          <input
            type="password"
            autoComplete="off"
            value={token}
            onChange={(event) => setToken(event.target.value)}
            disabled={busy || !connected}
          />
        </label>
      </div>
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
