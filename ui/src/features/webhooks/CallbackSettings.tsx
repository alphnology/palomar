import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, ConfirmButton } from "../../components/ui/Primitives";
import { request as fetch } from "../../lib/api/client";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Snapshot, Webhook } from "../../protocol";
import { Form } from "../../components/ui/Form";

async function configure(payload: unknown, path = "/_palomar/webhook") {
  await fetch(path, {
    method: path === "/_palomar/webhook" ? "PUT" : "POST",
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
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const phone = resolvePhone(state?.data.phone_numbers ?? {}, phoneId);
  const configured =
    scope === "app"
      ? state?.data.subscriptions.app_callback
      : scope === "waba"
        ? state?.data.subscriptions.waba_callback
        : phone
          ? state?.data.subscriptions.phone_callbacks[phone.id]
          : undefined;
  const scopeName =
    scope === "app"
      ? "app"
      : scope === "waba"
        ? "WABA override"
        : "phone override";
  function save(event: FormEvent) {
    event.preventDefault();
    void apply(url);
  }
  async function apply(url: string) {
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
          : scope === "app"
            ? "App callback cleared. Overrides still receive message webhooks."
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
  // The saved URL's query string never reaches the browser, so the server re-runs the
  // handshake against its own copy.
  async function verifyAgain() {
    setPending(true);
    setNotice(null);
    setError(null);
    try {
      await configure(
        {
          scope,
          waba_id: state?.data.waba_id,
          verify_token: token,
          phone_number_id: phone?.id,
        },
        "/_palomar/webhook/verify",
      );
      setNotice(
        "Saved callback answered the verification challenge. Nothing changed.",
      );
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not verify the callback.",
      );
    } finally {
      setPending(false);
    }
  }
  return (
    <section className="panel quick-send callback-settings">
      <div className="panel-heading">
        <h2>Webhook callbacks</h2>
      </div>
      <p className="muted">
        For message webhooks, phone overrides WABA and WABA overrides app.
        Template and account webhooks always use the app callback. URL queries
        and verification tokens are hidden from saved configuration views.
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
      <PhonePicker
        label="Callback phone number"
        phones={Object.values(state?.data.phone_numbers ?? {})}
        value={phoneId ?? phone?.id}
        onChange={setPhoneId}
        disabled={pending || !connected}
      />
      <Form onSubmit={(event) => void save(event)}>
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
            placeholder="Receiver URL, e.g. http://127.0.0.1:3000/webhook"
            maxLength={2048}
          />
        </label>
        {configured && !url && (
          <small className="field-hint">
            Saved: {configured}. Verify again checks the saved URL, including
            any hidden query string; enter a URL to replace it.
          </small>
        )}
        <div className="form-actions">
          <Button
            variant="primary"
            disabled={
              !connected ||
              pending ||
              !url ||
              !token ||
              (scope === "phone" && !phone)
            }
          >
            {pending ? "Verifying…" : "Verify and save callback"}
          </Button>
          {configured && !url && (
            <Button
              type="button"
              disabled={!connected || pending || !token}
              onClick={() => void verifyAgain()}
            >
              Verify again
            </Button>
          )}
          {configured && (
            <ConfirmButton
              disabled={!connected || pending}
              title={`Clear ${scopeName} callback?`}
              description={`Webhooks for this scope will fall back to the next configured callback, or stop being delivered.`}
              confirmLabel="Clear callback"
              cancelLabel="Keep callback"
              onConfirm={() => apply("")}
            >
              Clear {scopeName} callback
            </ConfirmButton>
          )}
        </div>
      </Form>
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

const SETUP_RECIPE =
  "https://github.com/alphnology/palomar/blob/main/docs/webhooks.md#webhook-delivery";

/** Names the subscription a held capture lacks; Meta delivers only with both. */
export function MissingSubscriptionNotice({
  missing,
}: {
  missing: NonNullable<Webhook["missing_subscription"]>;
}) {
  const steps = [
    missing.waba &&
      "the WABA has not subscribed the app (POST /{waba}/subscribed_apps)",
    missing.field &&
      `the app is not subscribed to the ${missing.field} field (POST /{app}/subscriptions)`,
  ].filter(Boolean);
  return (
    <p className="notice" role="note">
      Held, not sent: {steps.join(", and ")}. Subscribe it, then redeliver.{" "}
      <a href={SETUP_RECIPE} target="_blank" rel="noreferrer">
        Setup steps
      </a>
    </p>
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
  // Attempts numbered above `after` belong to the redelivery started here.
  const [started, setStarted] = useState<{ id: string; after: number } | null>(
    null,
  );
  const active = ["pending", "sending", "retrying"].includes(webhook.status);
  const isNew = (number: number) =>
    started?.id === webhook.id && number > started.after;
  async function redeliver() {
    setPending(true);
    setError(null);
    setStarted(null);
    try {
      await fetch(
        `/_palomar/webhooks/${encodeURIComponent(webhook.id)}/redeliver`,
        { method: "POST", signal: AbortSignal.timeout(10000) },
      );
      setStarted({
        id: webhook.id,
        after: Math.max(
          0,
          ...webhook.attempts.map((attempt) => attempt.number),
        ),
      });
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
      {webhook.missing_subscription && (
        <MissingSubscriptionNotice missing={webhook.missing_subscription} />
      )}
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
                <tr
                  key={attempt.number}
                  className={isNew(attempt.number) ? "new-attempt" : undefined}
                >
                  <td>
                    {attempt.number}
                    {isNew(attempt.number) && (
                      <span className="new-attempt-tag">New</span>
                    )}
                  </td>
                  <td>{attempt.endpoint}</td>
                  <td>{attempt.status_code ?? attempt.error ?? "Unknown"}</td>
                  <td>{attempt.duration_ms} ms</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {started?.id === webhook.id && !error && (
        <p className="action-notice" role="status">
          Redelivery started with the same signed bytes. New attempts are marked
          New above.
        </p>
      )}
      {error && (
        <p className="action-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
