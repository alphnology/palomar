import { useEffect, useState } from "react";
import { Button, Dialog } from "../../components/ui/Primitives";
import type { Snapshot } from "../../protocol";
import { previewTest, sendTest } from "./api";
import type { WebhookField, TestPreview, TestCommand } from "./api";
export function WebhookTestDialog({
  field,
  version,
  state,
  connected,
  close,
}: {
  field: WebhookField;
  version: string;
  state: Snapshot;
  connected: boolean;
  close: () => void;
}) {
  const [scenario, setScenario] = useState(field.scenarios[0]!);
  const [phoneId, setPhoneId] = useState(
    Object.keys(state.data.phone_numbers)[0] ?? "",
  );
  const [preview, setPreview] = useState<TestPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const owner = state.data.waba_id;
  const phone = state.data.phone_numbers[phoneId];
  const payload: TestCommand = {
    field: field.name,
    version,
    scenario,
    waba_id: owner,
    ...(field.name === "messages" ? { phone_number_id: phone?.id ?? "" } : {}),
  };
  const serialized = JSON.stringify(payload);
  const routing = JSON.stringify(state.data.subscriptions);
  useEffect(() => {
    setPreview(null);
    setIssue(null);
    setNotice(null);
    const controller = new AbortController();
    if (connected)
      void previewTest(JSON.parse(serialized) as TestCommand, controller.signal)
        .then((value) => {
          if (!controller.signal.aborted) setPreview(value);
        })
        .catch((error: unknown) => {
          if (!controller.signal.aborted)
            setIssue(
              error instanceof Error
                ? error.message
                : "Could not preview the event.",
            );
        });
    return () => controller.abort();
  }, [serialized, connected, routing]);
  async function send() {
    setBusy(true);
    setIssue(null);
    setNotice(null);
    try {
      const id = await sendTest(payload);
      setNotice(
        `Test ${id} captured. Check the webhook journal for delivery, retries, or capacity failure.`,
      );
    } catch (error) {
      setIssue(
        error instanceof Error ? error.message : "Test delivery failed.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog
      title={`Test ${field.name}`}
      close={() => {
        if (!busy) close();
      }}
    >
      <p>
        Account: {state.data.wabas[owner]?.name} · <code>{owner}</code> ·{" "}
        {version}
      </p>
      <p className="muted">
        Synthetic test delivery does not create business resources or enable
        subscriptions. A test can be sent while unsubscribed.
      </p>
      <div className="quick-send">
        <label>
          Test scenario
          <select
            value={scenario}
            disabled={busy || !connected}
            onChange={(event) => setScenario(event.target.value)}
          >
            {field.scenarios.map((scenario) => (
              <option key={scenario}>{scenario}</option>
            ))}
          </select>
        </label>
        {field.name === "messages" && (
          <label>
            Test business number
            <select
              value={phone?.id ?? ""}
              disabled={busy || !connected}
              onChange={(event) => setPhoneId(event.target.value)}
            >
              <option value="" disabled>
                Choose an owned phone
              </option>
              {Object.values(state.data.phone_numbers).map((phone) => (
                <option key={phone.id} value={phone.id}>
                  {phone.display_phone_number} · {phone.id}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {preview && (
        <>
          <p>
            Effective callback:{" "}
            {preview.endpoint ?? "No verified callback configured"}
          </p>
          <p>
            {preview.subscribed
              ? "Natural delivery is subscribed."
              : "Natural delivery is not subscribed. This test does not change that."}
          </p>
          <h3>Payload preview</h3>
          <p className="muted">
            Send assigns a fresh capture ID and timestamp; the delivered body is
            preserved exactly in the journal.
          </p>
          <pre className="webhook-test-body" aria-label="Test payload preview">
            {preview.body}
          </pre>
        </>
      )}
      {issue && (
        <p className="notice error" role="alert">
          {issue}
        </p>
      )}
      {notice && (
        <p className="notice success" role="status">
          {notice}
        </p>
      )}
      <div className="dialog-actions">
        <Button autoFocus disabled={busy} onClick={close}>
          Close test
        </Button>
        <Button
          variant="primary"
          disabled={
            busy ||
            !connected ||
            !preview?.endpoint ||
            (field.name === "messages" && !phone)
          }
          onClick={() => void send()}
        >
          {busy ? "Sending…" : "Send test event"}
        </Button>
      </div>
    </Dialog>
  );
}
