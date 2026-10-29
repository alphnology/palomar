import { useCredential } from "../../state/credentials";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Snapshot } from "../../protocol";
import { sendJson, failure } from "../../lib/api/messages";
export function QuickSend({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [to, setTo] = useState("15551230001");
  const [body, setBody] = useState("");
  const [token, setToken] = useCredential(state?.data.waba_id);
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const phones = Object.values(state?.data.phone_numbers ?? {});
  const phone =
    phoneId === null ? phones[0] : state?.data.phone_numbers[phoneId];
  async function submit(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setNotice(null);
    setError(null);
    try {
      if (!phone) throw new Error("Wait for a business number before sending.");
      await sendJson(
        `/v26.0/${phone.id}/messages`,
        "POST",
        { messaging_product: "whatsapp", to, type: "text", text: { body } },
        token,
      );
      setBody("");
      setNotice(
        "Message accepted. Watch the simulator and webhook journal for delivery or failure.",
      );
    } catch (error) {
      setError(failure(error));
    } finally {
      setPending(false);
    }
  }
  return (
    <section className="panel quick-send">
      <div className="panel-heading">
        <h2>Send a text message</h2>
        <span className="tag">GRAPH API</span>
      </div>
      <form onSubmit={(event) => void submit(event)}>
        <div className="send-fields">
          <label>
            Business number
            <select
              aria-label="Text sending business number"
              value={phone?.id ?? ""}
              onChange={(event) => setPhoneId(event.target.value)}
              disabled={pending || !connected}
            >
              <option value="" disabled>
                Choose a business number
              </option>
              {phones.map((phone) => (
                <option key={phone.id} value={phone.id}>
                  {phone.verified_name} · {phone.display_phone_number}
                </option>
              ))}
            </select>
          </label>
          <label>
            Recipient
            <input
              value={to}
              onChange={(event) => setTo(event.target.value)}
              required
              inputMode="tel"
              maxLength={16}
            />
          </label>
          <label>
            Access token
            <input
              type="password"
              value={token}
              onChange={(event) => setToken(event.target.value)}
              autoComplete="off"
              required
            />
          </label>
        </div>
        <label>
          Message
          <textarea
            value={body}
            onChange={(event) => setBody(event.target.value)}
            maxLength={4096}
            rows={3}
            required
          />
        </label>
        <div className="send-footer">
          <p className="muted">
            {state?.settings.enforce_window
              ? "24-hour window enforced. Send an inbound message first."
              : "24-hour window enforcement is off."}
          </p>
          <button
            className="primary"
            disabled={
              !connected || pending || !phone || !body.trim() || !token.trim()
            }
          >
            {pending ? "Sending…" : "Send as business"}
          </button>
        </div>
      </form>
      {notice && (
        <p className="action-notice" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p className="action-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
