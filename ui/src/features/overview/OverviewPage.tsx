import { useState } from "react";
import type { LiveModel } from "../../state/model";
import { Card, PageTitle, Button } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
function Resource({ label, value }: { label: string; value: string }) {
  const [notice, setNotice] = useState("");
  return (
    <div className="resource">
      <div>
        <span className="label">{label}</span>
        <code>{value}</code>
      </div>
      <Button
        onClick={() =>
          void navigator.clipboard.writeText(value).then(
            () => setNotice("Copied"),
            () => setNotice("Select the value to copy manually."),
          )
        }
        aria-label={`Copy ${label}`}
      >
        Copy
      </Button>
      {notice && <small role="status">{notice}</small>}
    </div>
  );
}
export function OverviewPage({ model }: { model: LiveModel }) {
  const state = model.snapshot;
  if (!state)
    return <p className="empty">Waiting for the emulator snapshot…</p>;
  const waba = state.data.wabas[state.data.waba_id]!;
  const counters = [
    [
      "Outbound messages",
      state.data.messages.filter((message) => message.direction === "outbound")
        .length,
    ],
    [
      "Inbound messages",
      state.data.messages.filter((message) => message.direction === "inbound")
        .length,
    ],
    ["Templates", Object.keys(state.data.templates).length],
    ["Webhook captures", state.data.webhooks.length],
  ] as const;
  const origin =
    typeof window === "undefined"
      ? "http://127.0.0.1:4590"
      : window.location.origin.includes(":5173")
        ? "http://127.0.0.1:4590"
        : window.location.origin;
  return (
    <>
      <PageTitle
        title={waba.name}
        description="WhatsApp Business Account · local development workspace"
      >
        <Link className="primary" href={portalHref(waba.id, "messages")}>
          Send test message
        </Link>
      </PageTitle>
      <div className="metrics">
        {counters.map(([label, value]) => (
          <div className="metric" key={label}>
            <span className="label">{label}</span>
            <strong>{value}</strong>
            <span className="muted">This account</span>
          </div>
        ))}
      </div>
      <div className="workspace-grid">
        <Card
          title="Connect your app"
          detail="Point your client at the local Graph API. Use your configured token."
        >
          <Resource label="Base URL" value={`${origin}/v26.0`} />
          <Resource label="WABA ID" value={waba.id} />
          <Resource label="App ID" value={state.data.app_id} />
          {Object.values(state.data.phone_numbers).map((phone) => (
            <Resource
              key={phone.id}
              label={`Phone number ID · ${phone.display_phone_number}`}
              value={phone.id}
            />
          ))}
          <p className="muted">
            Graph authentication: {state.settings.auth_mode}. Credentials are
            entered in send forms and are not returned by the state API.
          </p>
        </Card>
        <Card
          title="Live activity"
          detail="Captured events for this account, newest first."
        >
          {state.data.messages.length === 0 ? (
            <p className="empty">
              No messages yet. Send a test message or reply in the simulator.
            </p>
          ) : (
            <ul className="activity-list">
              {state.data.messages
                .slice(-8)
                .reverse()
                .map((message) => (
                  <li key={message.id}>
                    <span
                      className={`tag ${message.status === "failed" ? "status-failed" : ""}`}
                    >
                      {message.direction} · {message.status}
                    </span>
                    <p>
                      {message.body || message.media?.filename || "Message"}
                    </p>
                    <small>
                      +{message.wa_id} · {message.phone_number_id}
                    </small>
                  </li>
                ))}
            </ul>
          )}
        </Card>
      </div>
      <Card title="Phone numbers">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Number</th>
                <th>Name</th>
                <th>Phone number ID</th>
                <th>Registration</th>
              </tr>
            </thead>
            <tbody>
              {Object.values(state.data.phone_numbers).map((phone) => (
                <tr key={phone.id}>
                  <td>{phone.display_phone_number}</td>
                  <td>{phone.verified_name}</td>
                  <td>
                    <code>{phone.id}</code>
                  </td>
                  <td>{state.data.phone_settings[phone.id]?.registration}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <Link href={portalHref(waba.id, "phones")}>Manage phone numbers</Link>
      </Card>
    </>
  );
}
