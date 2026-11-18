import { Button, ConfirmButton } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Snapshot } from "../../protocol";
import { controlRequest } from "../../lib/api/client";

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
      <h2>Fault injection</h2>
      <p className="muted">
        {owner
          ? "These rules apply to the selected WABA. Instance-wide rules may also apply."
          : "Instance-wide controls: unscoped rules affect every WABA, and clear removes every rule."}{" "}
        Rules match outbound message types in insertion order. Synchronous
        faults reject acceptance; asynchronous faults emit failed status
        webhooks. Exhausted rules remain visible until removed.
      </p>
      <form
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
            Failure mode
            <select
              value={mode}
              onChange={(event) => setMode(event.target.value)}
              disabled={disabled}
            >
              <option value="async">Asynchronous</option>
              <option value="sync">Synchronous</option>
            </select>
          </label>
          <label>
            Error code
            <input
              type="number"
              min={1}
              max={999999}
              step={1}
              required
              value={code}
              onChange={(event) => setCode(event.target.valueAsNumber)}
              disabled={disabled}
            />
          </label>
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
      </form>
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
