import { registrationLabel } from "../phones/labels";
import type { LiveModel } from "../../state/model";
import { Card, PageTitle, CopyButton } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
import { describeCall } from "../simulator/CallControl";
import type { Call, Message } from "../../protocol";
// CopyButton handles plain-http origins, where the clipboard API is missing.
function Resource({ label, value }: { label: string; value: string }) {
  return (
    <div className="resource">
      <div>
        <span className="label">{label}</span>
        <code>{value}</code>
      </div>
      <CopyButton value={value} aria-label={`Copy ${label}`} />
    </div>
  );
}
/** The overview summarizes; the Phone numbers page lists and manages every number. */
const OVERVIEW_PHONE_IDS = 3;
const OVERVIEW_PHONE_ROWS = 10;
const ACTIVITY_ROWS = 8;

type Activity =
  | { kind: "message"; at: number; message: Message }
  | { kind: "call"; at: number; call: Call };

/** The newest messages and calls, newest first. */
export function recentActivity(messages: Message[], calls: Call[]): Activity[] {
  const items: Activity[] = [
    ...messages.slice(-ACTIVITY_ROWS).map((message) => ({
      kind: "message" as const,
      at: Number(message.timestamp),
      message,
    })),
    ...calls.map((call) => ({
      kind: "call" as const,
      at: call.end_time ?? call.start_time ?? call.created_at,
      call,
    })),
  ];
  return items.sort((a, b) => b.at - a.at).slice(0, ACTIVITY_ROWS);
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
  const phones = Object.values(state.data.phone_numbers);
  const firstPhone = phones.find((phone) => phone.waba_id === waba.id);
  const phonesHref = portalHref(waba.id, "phones");
  const recipient =
    Object.values(state.data.sessions)[0]?.wa_id ?? "15551230001";
  const token =
    state.settings.auth_mode === "lenient" ? "EMULATOR_TOKEN" : "$TOKEN";
  const curl = firstPhone
    ? [
        `curl -X POST '${origin}/v26.0/${firstPhone.id}/messages' \\`,
        `  -H "Authorization: Bearer ${token}" \\`,
        `  -H 'Content-Type: application/json' \\`,
        `  -d '{"messaging_product":"whatsapp","to":"${recipient}","type":"text","text":{"body":"Hello from Palomar"}}'`,
      ].join("\n")
    : "";
  return (
    <>
      <PageTitle
        title={waba.name}
        description="WhatsApp Business Account · local development workspace"
      >
        <Link className="primary" href={portalHref(waba.id, "messages")}>
          Send a message
        </Link>
      </PageTitle>
      <div className="metrics">
        {counters.map(([label, value]) => (
          <div className="metric" key={label}>
            <span className="label">{label}</span>
            <strong>{value}</strong>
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
          {phones.slice(0, OVERVIEW_PHONE_IDS).map((phone) => (
            <Resource
              key={phone.id}
              label={`Phone number ID · ${phone.display_phone_number}`}
              value={phone.id}
            />
          ))}
          {phones.length > OVERVIEW_PHONE_IDS && (
            <Link className="card-link" href={phonesHref}>
              View all {phones.length} phone number IDs →
            </Link>
          )}
          {firstPhone && (
            <div className="resource resource--snippet">
              <div>
                <span className="label">Try it: send a text message</span>
                <pre>
                  <code>{curl}</code>
                </pre>
              </div>
              <CopyButton value={curl} aria-label="Copy curl example" />
            </div>
          )}
          <p className="muted connect-note">
            {state.settings.auth_mode === "lenient" ? (
              <>
                Any token works right now (lenient authentication). Switch to
                strict in Settings to test real tokens.
              </>
            ) : (
              <>
                Authentication is strict: use the admin token or a scoped token
                from Settings. Run <code>export TOKEN=&lt;token&gt;</code>{" "}
                before the example.
              </>
            )}{" "}
            Your token stays in this browser; Palomar never sends it back.
          </p>
        </Card>
        <Card
          title="Live activity"
          detail="Captured events for this account, newest first."
        >
          {state.data.messages.length === 0 && !state.data.calls?.length ? (
            <p className="empty">
              No messages yet.{" "}
              <Link href={portalHref(waba.id, "messages")}>
                Send one from Messages
              </Link>{" "}
              or <Link href="/simulator">write as a user in the simulator</Link>
              .
            </p>
          ) : (
            <ul className="activity-list">
              {recentActivity(state.data.messages, state.data.calls ?? []).map(
                (item) =>
                  item.kind === "call" ? (
                    <li key={item.call.id}>
                      <span className="tag">call · {item.call.state}</span>
                      <p>{describeCall(item.call)}</p>
                      <small>
                        +{item.call.wa_id} · {item.call.phone_number_id}
                      </small>
                    </li>
                  ) : (
                    <li key={item.message.id}>
                      <span
                        className={`tag ${item.message.status === "failed" ? "status-failed" : ""}`}
                      >
                        {item.message.direction} · {item.message.status}
                      </span>
                      <p>
                        {item.message.body ||
                          item.message.media?.filename ||
                          "Message"}
                      </p>
                      <small>
                        +{item.message.wa_id} · {item.message.phone_number_id}
                      </small>
                    </li>
                  ),
              )}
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
              {phones.slice(0, OVERVIEW_PHONE_ROWS).map((phone) => (
                <tr key={phone.id}>
                  <td>{phone.display_phone_number}</td>
                  <td>{phone.verified_name}</td>
                  <td>
                    <code>{phone.id}</code>
                  </td>
                  <td>
                    {registrationLabel(state.data.phone_settings[phone.id])}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {phones.length > OVERVIEW_PHONE_ROWS && (
          <p className="table-footer muted">
            Showing {OVERVIEW_PHONE_ROWS} of {phones.length} numbers
          </p>
        )}
        <Link className="card-link" href={phonesHref}>
          {phones.length > OVERVIEW_PHONE_ROWS
            ? `Search and manage all ${phones.length} numbers →`
            : "Manage phone numbers →"}
        </Link>
      </Card>
    </>
  );
}
