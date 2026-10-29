import { useState } from "react";
import type { Snapshot } from "../../lib/protocol";
import { DeliveryDetails } from "./CallbackSettings";
export function WebhookJournal({
  state,
  connected = false,
}: {
  state: Snapshot | null;
  connected?: boolean;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const [pretty, setPretty] = useState(false);
  const [filter, setFilter] = useState("all");
  const webhooks = [...(state?.data.webhooks ?? [])].reverse();
  const visible = webhooks.filter(
    (hook) => filter === "all" || hook.status === filter,
  );
  const current = selected
    ? webhooks.find((hook) => hook.id === selected)
    : visible[0];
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
            ].map((status) => (
              <option key={status}>{status}</option>
            ))}
          </select>
        </label>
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
                        {hook.id}
                        {hook.test && (
                          <small>
                            Test · {hook.test.field} · {hook.test.scenario}
                          </small>
                        )}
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
                <p className="muted">
                  The signature covers the exact UTF-8 bytes of the body below.
                </p>
                <DeliveryDetails webhook={current} connected={connected} />
                <h3>Headers</h3>
                <pre className="webhook-headers">
                  {Object.entries(current.headers)
                    .map(([key, value]) => `${key}: ${value}`)
                    .join("\n")}
                </pre>
                <h3>Payload</h3>
                <label className="checkbox-row">
                  <input
                    type="checkbox"
                    checked={pretty}
                    onChange={(event) => setPretty(event.target.checked)}
                  />
                  Format JSON for reading (raw bytes unchanged)
                </label>
                <pre
                  className="webhook-body"
                  aria-label={`Body of ${current.id}`}
                >
                  {pretty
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
