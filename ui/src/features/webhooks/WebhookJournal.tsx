import { useEffect, useState } from "react";
import type { Snapshot } from "../../lib/protocol";
import type { Webhook } from "../../lib/protocol/types";
import { CopyButton } from "../../components/ui/Primitives";
import { DeliveryDetails } from "./CallbackSettings";

type Json = Record<string, unknown>;
const object = (value: unknown): Json =>
  typeof value === "object" && value !== null ? (value as Json) : {};
const text = (value: unknown) => (typeof value === "string" ? value : "");

/** The field and a one-line description of a capture, read from its signed body. */
// Captures are immutable records, so each one is parsed once rather than on
// every render triggered by unrelated live events.
const summaries = new WeakMap<Webhook, { field: string; summary: string }>();
export function captureSummary(webhook: Webhook): {
  field: string;
  summary: string;
} {
  let cached = summaries.get(webhook);
  if (!cached) {
    cached = summarize(webhook);
    summaries.set(webhook, cached);
  }
  return cached;
}
function summarize(webhook: Webhook): {
  field: string;
  summary: string;
} {
  let change: Json = {};
  try {
    const entry = object(
      (object(JSON.parse(webhook.body)).entry as unknown[])?.[0],
    );
    change = object((entry.changes as unknown[])?.[0]);
  } catch {
    return { field: "unknown", summary: "Unreadable body" };
  }
  const field = text(change.field) || "unknown";
  const value = object(change.value);
  const status = object((value.statuses as unknown[] | undefined)?.[0]);
  const message = object((value.messages as unknown[] | undefined)?.[0]);
  const call = object((value.calls as unknown[] | undefined)?.[0]);
  if (text(call.event)) return { field, summary: callSummary(call) };
  if (text(status.status))
    return {
      field,
      summary: `${text(status.type) === "call" ? "Call" : "Status"} ${text(status.status)} · to ${text(status.recipient_id)}`,
    };
  const permission = object(object(message.interactive).call_permission_reply);
  if (text(permission.response))
    return {
      field,
      summary: [
        `Call permission ${text(permission.response)}`,
        text(permission.response_source) === "automatic" ? "automatic" : "",
        `from ${text(message.from)}`,
      ]
        .filter(Boolean)
        .join(" · "),
    };
  if (text(message.type))
    return {
      field,
      summary: `Inbound ${text(message.type)} · from ${text(message.from)}`,
    };
  const event = text(value.event);
  const name = text(value.message_template_name);
  return {
    field,
    summary: [event, name].filter(Boolean).join(" · ") || "Event",
  };
}

/** `connect`/`terminate`: who called whom, and how a terminated call ended. */
function callSummary(call: Json): string {
  const business = text(call.direction) === "BUSINESS_INITIATED";
  const user = business ? text(call.to) : text(call.from);
  const parts = [
    `Call ${text(call.event)}`,
    business ? `to ${user}` : `from ${user}`,
  ];
  if (text(call.event) === "terminate")
    parts.push(
      typeof call.duration === "number" ? `${call.duration} s` : "not answered",
    );
  return parts.join(" · ");
}

/** A curl command that replays the exact signed bytes against a local receiver. */
export function headerText(webhook: Webhook): string {
  return Object.entries(webhook.headers)
    .map(([key, value]) => `${key}: ${value}`)
    .join("\n");
}
/** Captures with no callback have nowhere to replay to, so curl gets a visible placeholder. */
export const RECEIVER_PLACEHOLDER = "<YOUR_RECEIVER_URL>";
export function curlCommand(webhook: Webhook): string {
  const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`;
  const headers = Object.entries(webhook.headers)
    .map(([key, value]) => ` \\\n  -H ${quote(`${key}: ${value}`)}`)
    .join("");
  return `curl -X POST ${quote(webhook.endpoint ?? RECEIVER_PLACEHOLDER)}${headers} \\\n  --data-binary ${quote(webhook.body)}`;
}
export function WebhookJournal({
  state,
  connected = false,
}: {
  state: Snapshot | null;
  connected?: boolean;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const [raw, setRaw] = useState(false);
  const [filter, setFilter] = useState("all");
  const [fieldFilter, setFieldFilter] = useState("all");
  const webhooks = [...(state?.data.webhooks ?? [])].reverse();
  const fields = [
    ...new Set(webhooks.map((hook) => captureSummary(hook).field)),
  ].sort();
  const visible = webhooks.filter(
    (hook) =>
      (filter === "all" || hook.status === filter) &&
      (fieldFilter === "all" || captureSummary(hook).field === fieldFilter),
  );
  const current = selected
    ? webhooks.find((hook) => hook.id === selected)
    : visible[0];
  // Pin the capture being read so a new delivery does not replace it; the
  // newest capture is still shown first in the list.
  const newest = visible[0]?.id;
  useEffect(() => {
    if (selected === null && newest) setSelected(newest);
  }, [selected, newest]);
  return (
    <section className="panel webhook-panel">
      <div className="panel-heading">
        <div>
          <h2>Webhook journal</h2>
          <p className="muted">
            Signed payloads · latest 256 events · delivery attempts and
            redelivery
          </p>
        </div>
        <div className="journal-filters">
          <label>
            Field
            <select
              value={fieldFilter}
              onChange={(event) => {
                setFieldFilter(event.target.value);
                setSelected(null);
              }}
            >
              <option value="all">All fields</option>
              {fields.map((field) => (
                <option key={field}>{field}</option>
              ))}
            </select>
          </label>
          <label>
            Status
            <select
              value={filter}
              onChange={(event) => {
                setFilter(event.target.value);
                setSelected(null);
              }}
            >
              <option value="all">All captures</option>
              {[
                "delivered",
                "failed",
                "no_endpoint",
                "not_subscribed",
                "pending",
                "sending",
                "retrying",
                "queue_full",
                "dropped",
              ].map((status) => (
                <option key={status}>{status}</option>
              ))}
            </select>
          </label>
        </div>
      </div>
      {webhooks.length === 0 ? (
        <p className="empty">
          Send a message or reply from a simulated phone to capture a webhook.
        </p>
      ) : (
        <div className="webhook-workspace">
          <div className="table-scroll">
            <table>
              <caption className="sr-only">Captured deliveries</caption>
              <thead>
                <tr>
                  <th>Capture</th>
                  <th>Status</th>
                  <th>Attempts</th>
                </tr>
              </thead>
              <tbody>
                {visible.map((hook) => (
                  <tr
                    key={hook.id}
                    className={current?.id === hook.id ? "selected-row" : ""}
                  >
                    <td>
                      <button
                        className="row-select"
                        onClick={() => setSelected(hook.id)}
                        aria-pressed={current?.id === hook.id}
                      >
                        <span className="capture-field">
                          {captureSummary(hook).field}
                          {hook.test && " · test"}
                        </span>
                        <small>
                          {hook.test
                            ? hook.test.scenario
                            : captureSummary(hook).summary}
                        </small>
                        <small className="capture-id">{hook.id}</small>
                      </button>
                    </td>
                    <td>
                      <span className="tag">{hook.status}</span>
                    </td>
                    <td>{hook.total_attempts}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {visible.length === 0 && (
              <p className="empty">No captures match this filter.</p>
            )}
          </div>
          <div className="webhook-inspector">
            {current ? (
              <>
                <h3>{current.id}</h3>
                {current.test && (
                  <p className="notice">
                    Synthetic test · {current.test.field} ·{" "}
                    {current.test.version} · {current.test.scenario}
                  </p>
                )}
                {current.scenario && (
                  <p className="notice">
                    Local scenario · seed {current.scenario.seed} · capture{" "}
                    {current.scenario.sequence} ·{" "}
                    {current.scenario.dropped
                      ? "dropped"
                      : `${current.scenario.copies} copies, ${current.scenario.delay_ms} ms initial delay`}
                  </p>
                )}
                <p className="muted">
                  The signature covers the exact UTF-8 bytes of the body below.
                </p>
                <DeliveryDetails webhook={current} connected={connected} />
                <div className="table-heading">
                  <h3>Headers</h3>
                  <span className="copy-actions">
                    <CopyButton
                      value={headerText(current)}
                      label="Copy headers"
                    />
                    {current.headers["X-Hub-Signature-256"] && (
                      <CopyButton
                        value={current.headers["X-Hub-Signature-256"]}
                        label="Copy signature"
                      />
                    )}
                    <CopyButton
                      value={curlCommand(current)}
                      label={
                        current.endpoint
                          ? "Copy as curl"
                          : "Copy as curl (add your URL)"
                      }
                    />
                  </span>
                </div>
                <pre className="webhook-headers">{headerText(current)}</pre>
                <div className="table-heading">
                  <h3>Payload</h3>
                  <CopyButton value={current.body} label="Copy raw body" />
                </div>
                <label className="checkbox-row">
                  <input
                    type="checkbox"
                    checked={raw}
                    onChange={(event) => setRaw(event.target.checked)}
                  />
                  Show the exact signed bytes (formatted view is for reading)
                </label>
                <pre
                  className="webhook-body"
                  aria-label={`Body of ${current.id}`}
                >
                  {!raw
                    ? (() => {
                        try {
                          return JSON.stringify(
                            JSON.parse(current.body),
                            null,
                            2,
                          );
                        } catch {
                          return current.body;
                        }
                      })()
                    : current.body}
                </pre>
              </>
            ) : (
              <p className="empty">
                The selected capture is no longer available. Choose another
                capture.
              </p>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
