import { Button, ConfirmButton } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Snapshot } from "../../protocol";
import { controlRequest } from "../../lib/api/client";
import { Form } from "../../components/ui/Form";

/** What common Cloud API error codes mean, summarized from Meta's error code reference. */
const ERROR_MEANINGS: Record<number, string> = {
  131026: "Message undeliverable, e.g. not a WhatsApp number",
  131047: "More than 24 hours since the user last replied",
  131049: "Not delivered to keep ecosystem engagement healthy",
  131051: "Unsupported message type",
  131056: "Too many messages to the same user too quickly",
  130429: "Throughput limit reached",
  131000: "Failed for an unknown reason",
  131053: "Media could not be uploaded",
  132001: "Template doesn't exist in that language or isn't approved",
  132015: "Template paused for low quality",
  132016: "Template permanently disabled for low quality",
  133010: "Phone number not registered",
};

export function FaultPanel({
  state,
  connected,
  wabaId,
}: {
  state: Snapshot | null;
  connected: boolean;
  wabaId?: string | null;
}) {
  const owner = wabaId === undefined ? state?.data.waba_id : wabaId;
  const query = owner ? `?waba_id=${encodeURIComponent(owner)}` : "";
  const [recipient, setRecipient] = useState("");
  const [kind, setKind] = useState("text");
  const [mode, setMode] = useState("async");
  const [code, setCode] = useState(131026);
  const [count, setCount] = useState(1);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  async function action(path: string, method: string, body?: unknown) {
    setBusy(true);
    setIssue(null);
    try {
      await controlRequest(path, method, body);
    } catch (error) {
      setIssue(error instanceof Error ? error.message : "Fault update failed.");
    } finally {
      setBusy(false);
    }
  }
  const disabled = busy || !connected;
  return (
    <section className="panel quick-send">
      <h2>Fault rules</h2>
      <p className="muted">
        {owner
          ? "Make the next few messages from this WABA fail, to test how your app copes. Rules for all WABAs may apply too."
          : "Rules here apply to every WABA, and clearing removes every rule."}{" "}
        Rules run in the order you add them. An immediate failure rejects the
        send request; a delivery failure sends a “failed” status webhook
        instead. Used-up rules stay listed until you remove them.
      </p>
      <Form
        onSubmit={(event) => {
          event.preventDefault();
          void action("/_palomar/faults", "POST", {
            ...(recipient.trim() ? { recipient: recipient.trim() } : {}),
            ...(owner ? { waba_id: owner } : {}),
            message_type: kind,
            mode,
            code,
            count,
          });
        }}
      >
        <div className="send-fields">
          <label>
            Recipient (optional)
            <input
              value={recipient}
              onChange={(event) => setRecipient(event.target.value)}
              placeholder="All users"
              disabled={disabled}
            />
          </label>
          <label>
            Message type
            <select
              value={kind}
              onChange={(event) => setKind(event.target.value)}
              disabled={disabled}
            >
              {[
                "text",
                "template",
                "image",
                "document",
                "audio",
                "video",
                "sticker",
                "location",
                "contacts",
                "interactive",
                "reaction",
              ].map((value) => (
                <option key={value}>{value}</option>
              ))}
            </select>
          </label>
          <label>
            When it fails
            <select
              value={mode}
              onChange={(event) => setMode(event.target.value)}
              disabled={disabled}
            >
              <option value="async">On delivery (failed status webhook)</option>
              <option value="sync">Immediately (send request rejected)</option>
            </select>
          </label>
          <div className="field">
            <label>
              <span className="field-label">Error code</span>
              <input
                type="number"
                min={1}
                max={999999}
                step={1}
                required
                list="fault-codes"
                value={code}
                onChange={(event) => setCode(event.target.valueAsNumber)}
                disabled={disabled}
              />
            </label>
            <datalist id="fault-codes">
              {Object.entries(ERROR_MEANINGS).map(([value, meaning]) => (
                <option key={value} value={value}>
                  {meaning}
                </option>
              ))}
            </datalist>
            <small className="field-hint">
              {ERROR_MEANINGS[code] ?? "Any Graph error code."}
            </small>
          </div>
          <label>
            Matching sends
            <input
              type="number"
              min={1}
              max={1000}
              step={1}
              required
              value={count}
              onChange={(event) => setCount(event.target.valueAsNumber)}
              disabled={disabled}
            />
          </label>
        </div>
        <div className="form-actions">
          <Button variant="primary" disabled={disabled}>
            Add fault rule
          </Button>
        </div>
      </Form>
      <div className="table-heading">
        <h3>{owner ? "Rules for this WABA" : "Instance-wide rules"}</h3>
        <ConfirmButton
          variant="secondary"
          disabled={disabled || !state?.data.faults.length}
          title="Clear fault rules?"
          description={
            owner
              ? "Remove every fault rule for this WABA."
              : "Remove every instance-wide fault rule."
          }
          confirmLabel="Clear rules"
          cancelLabel="Keep rules"
          onConfirm={() => action(`/_palomar/faults${query}`, "DELETE")}
        >
          Clear fault rules
        </ConfirmButton>
      </div>
      {!state?.data.faults.length && (
        <p className="empty">No fault rules configured for this scope.</p>
      )}
      <ul className="fault-rules">
        {state?.data.faults.map((rule) => (
          <li key={rule.id}>
            <code>
              {rule.message_type} / {rule.mode} / {rule.code}
            </code>{" "}
            · {rule.recipient ?? "all users"} · {rule.remaining} remaining{" "}
            <Button
              disabled={disabled}
              aria-label={`Remove rule ${rule.id}`}
              onClick={() =>
                void action(
                  `/_palomar/faults/${encodeURIComponent(rule.id)}${query}`,
                  "DELETE",
                )
              }
            >
              Remove
            </Button>
          </li>
        ))}
      </ul>
      {issue && (
        <p role="alert" className="notice error">
          {issue}
        </p>
      )}
    </section>
  );
}
