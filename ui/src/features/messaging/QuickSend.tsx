import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Snapshot } from "../../protocol";
import { sendJson, failure, resultId } from "../../lib/api/messages";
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
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const phones = Object.values(state?.data.phone_numbers ?? {});
  const phone = resolvePhone(state?.data.phone_numbers ?? {}, phoneId);
  async function submit(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setNotice(null);
    setError(null);
    try {
      if (!phone) throw new Error("Wait for a business number before sending.");
      const result = await sendJson(
        `/v26.0/${phone.id}/messages`,
        "POST",
        { messaging_product: "whatsapp", to, type: "text", text: { body } },
        token,
      );
      // Keep anything typed while the request was in flight.
      setBody((current) => (current === body ? "" : current));
      setNotice({
        text: "Message accepted. Watch the simulator and webhook journal for delivery.",
        id: resultId(result),
      });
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
          <PhonePicker
            label="Business number"
            phones={phones}
            value={phoneId ?? phone?.id}
            onChange={setPhoneId}
            disabled={pending || !connected}
          />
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
          <Button
            variant="primary"
            disabled={
              !connected || pending || !phone || !body.trim() || !token.trim()
            }
          >
            {pending ? "Sending…" : "Send as business"}
          </Button>
        </div>
      </form>
      {notice && <ResultNotice className="action-notice" {...notice} />}
      {error && (
        <p className="action-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
