import { Button, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { useState } from "react";
import type { FormEvent } from "react";
import type { PhoneNumber, Snapshot } from "../../protocol";
import { sendJson, failure, resultId } from "../../lib/api/messages";
import { Form } from "../../components/ui/Form";
/** Who a send goes from and to; the Messages page sets it once for every sender. */
export interface SendTarget {
  phone: PhoneNumber | undefined;
  to: string;
}
export function QuickSend({
  state,
  connected,
  target: { phone, to },
}: {
  state: Snapshot | null;
  connected: boolean;
  target: SendTarget;
}) {
  const [body, setBody] = useState("");
  const [token] = useCredential(state?.data.waba_id);
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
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
      </div>
      <Form onSubmit={(event) => void submit(event)}>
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
              ? "The 24-hour reply window is on: the user must write first."
              : "The 24-hour reply window isn't enforced. Turn it on in Settings."}
          </p>
          <Button
            variant="primary"
            disabled={
              !connected ||
              pending ||
              !phone ||
              !to.trim() ||
              !body.trim() ||
              !token.trim()
            }
          >
            {pending ? "Sending…" : "Send as business"}
          </Button>
        </div>
      </Form>
      {notice && <ResultNotice className="action-notice" {...notice} />}
      {error && (
        <p className="action-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
