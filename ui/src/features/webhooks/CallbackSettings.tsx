import { Button } from "../../components/ui/Primitives";
import { request as fetch } from "../../lib/api/client";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Snapshot, Webhook } from "../../protocol";

async function configure(payload: unknown) {
  await fetch("/_emulator/webhook", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(15000),
  });
}

export function CallbackSettings({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [scope, setScope] = useState("app");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("emulator-verify-token");
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [phoneId, setPhoneId] = useState("");
  const phone =
    state?.data.phone_numbers[phoneId] ??
    Object.values(state?.data.phone_numbers ?? {})[0];
  async function save(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setNotice(null);
    setError(null);
    try {
      await configure({
        scope,
        waba_id: state?.data.waba_id,
        callback_url: url,
        verify_token: token,
        preserve_fields: true,
        phone_number_id: phone?.id,
      });
      setNotice(
        url
          ? "Callback verified and saved. New events use the configured callback precedence."
          : "Callback override cleared. Remaining callbacks keep their configured precedence.",
      );
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not configure the callback.",
      );
    } finally {
      setPending(false);
    }
  }
  return (
    <section className="panel quick-send callback-settings">
      <div className="panel-heading">
        <h2>Webhook callbacks</h2>
        <span className="tag">VERIFIED DELIVERY</span>
      </div>
      <p className="muted">
        Phone overrides WABA; WABA overrides app. URL queries and verification
        tokens are hidden from saved configuration views.
      </p>
      <dl className="callback-summary">
        <dt>App</dt>
        <dd>{state?.data.subscriptions.app_callback ?? "Not configured"}</dd>
        <dt>WABA override</dt>
        <dd>{state?.data.subscriptions.waba_callback ?? "Not configured"}</dd>
        <dt>Phone override</dt>
        <dd>
          {phone
            ? (state?.data.subscriptions.phone_callbacks[phone.id] ??
              "Not configured")
            : "Waiting for a phone"}
        </dd>
      </dl>
      <label>
        Callback phone number
        <select
          value={phone?.id ?? ""}
          onChange={(event) => setPhoneId(event.target.value)}
          disabled={pending || !connected}
        >
          {Object.values(state?.data.phone_numbers ?? {}).map((phone) => (
            <option key={phone.id} value={phone.id}>
              {phone.verified_name}
            </option>
          ))}
        </select>
      </label>
      <form onSubmit={(event) => void save(event)}>
        <div className="send-fields">
          <label>
            Callback scope
            <select
              value={scope}
              onChange={(event) => setScope(event.target.value)}
            >
              <option value="app">App default</option>
              <option value="waba">WABA override</option>
              <option value="phone">Business phone override</option>
            </select>
          </label>
          <label>
            Verification token
            <input
              type="password"
              value={token}
              onChange={(event) => setToken(event.target.value)}
              autoComplete="off"
              maxLength={4096}
            />
          </label>
        </div>
        <label>
          Callback URL
          <input
            type="url"
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            placeholder="http://127.0.0.1:3000/webhook"
            maxLength={2048}
          />
        </label>
        <div className="send-footer">
          <Button
            variant="primary"
            disabled={
              !connected ||
              pending ||
              (scope === "phone" && !phone) ||
              (!!url && !token)
            }
          >
            {pending
              ? "Verifying…"
              : url
                ? "Verify and save callback"
                : "Clear callback for scope"}
          </Button>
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

export function DeliveryDetails({
  webhook,
  connected,
}: {
  webhook: Webhook;
  connected: boolean;
}) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const active = ["pending", "sending", "retrying"].includes(webhook.status);
  async function redeliver() {
    setPending(true);
    setError(null);
    try {
      await fetch(
        `/_emulator/webhooks/${encodeURIComponent(webhook.id)}/redeliver`,
        { method: "POST", signal: AbortSignal.timeout(10000) },
      );
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not request redelivery.",
      );
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="delivery-details">
      <div className="send-footer">
        <p className="muted">
          {webhook.endpoint ?? "No callback selected"} ·{" "}
          {webhook.total_attempts}{" "}
          {webhook.total_attempts === 1 ? "attempt" : "attempts"}
        </p>
        <Button
          className="secondary"
          disabled={!connected || pending || active}
          onClick={() => void redeliver()}
        >
          {pending ? "Starting…" : "Redeliver"}
        </Button>
      </div>
      {webhook.attempts.length > 0 && (
        <div className="table-scroll">
          <table>
            <caption className="sr-only">
              Delivery attempts for {webhook.id}
            </caption>
            <thead>
              <tr>
                <th>Attempt</th>
                <th>Endpoint</th>
                <th>Result</th>
                <th>Duration</th>
              </tr>
            </thead>
            <tbody>
              {webhook.attempts.map((attempt) => (
                <tr key={attempt.number}>
                  <td>{attempt.number}</td>
                  <td>{attempt.endpoint}</td>
                  <td>{attempt.status_code ?? attempt.error ?? "Unknown"}</td>
                  <td>{attempt.duration_ms} ms</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {error && (
        <p className="action-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
