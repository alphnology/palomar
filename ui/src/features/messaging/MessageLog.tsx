import { Fragment, useState } from "react";
import type { Message, MessageStatus, Snapshot } from "../../lib/protocol";
import { CopyButton } from "../../components/ui/Primitives";
import { messageDate } from "./ChatChrome";
import { messagePreview } from "./ConversationActions";

const STATUSES: MessageStatus[] = [
  "accepted",
  "sent",
  "delivered",
  "read",
  "failed",
];

/** The Cloud API message type a row stands for, as a developer would send or receive it. */
export function messageKind(message: Message): string {
  if (message.template) return `template · ${message.template.name}`;
  if (message.flow) return "interactive · flow";
  if (message.media) return message.media.kind;
  if (message.rich) return message.rich.type;
  return "text";
}

function messageTime(message: Message): string {
  return messageDate(message.timestamp)?.toLocaleString() ?? "—";
}

/** Every message of the account with its current status, newest first. */
export function MessageLog({ state }: { state: Snapshot }) {
  const [filter, setFilter] = useState("");
  const [status, setStatus] = useState<MessageStatus | "">("");
  const phones = state.data.phone_numbers;
  const all = state.data.messages;
  const messages = all.filter(
    (message) =>
      (!status || message.status === status) &&
      `${message.id} ${message.wa_id} ${phones[message.phone_number_id]?.display_phone_number ?? message.phone_number_id} ${messageKind(message)} ${messagePreview(message)} ${message.error?.message ?? ""}`
        .toLowerCase()
        .includes(filter.toLowerCase()),
  );
  return (
    <section className="panel request-panel message-log">
      <div className="panel-heading">
        <div>
          <h2>Message history</h2>
          <p className="muted">
            Messages sent and received by this account · newest first
          </p>
        </div>
        <span className="tag">LIVE FEED</span>
      </div>
      <div className="form-grid">
        <label>
          Filter messages
          <input
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            placeholder="Message ID, user, number, type, or text"
          />
        </label>
        <label>
          Status
          <select
            value={status}
            onChange={(event) =>
              setStatus(event.target.value as MessageStatus | "")
            }
          >
            <option value="">All statuses</option>
            {STATUSES.map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="table-scroll">
        <table>
          <caption className="sr-only">Messages of this account</caption>
          <thead>
            <tr>
              <th>Time</th>
              <th>Direction</th>
              <th>Business number</th>
              <th>User</th>
              <th>Type</th>
              <th>Content</th>
              <th>Status</th>
              <th>Message ID</th>
            </tr>
          </thead>
          <tbody>
            {[...messages].reverse().map((message) => (
              <Fragment key={message.id}>
                <tr className={message.error ? "has-error" : ""}>
                  <td>{messageTime(message)}</td>
                  <td>
                    {message.direction === "outbound"
                      ? "Business → user"
                      : "User → business"}
                  </td>
                  <td>
                    {phones[message.phone_number_id]?.display_phone_number ??
                      message.phone_number_id}
                  </td>
                  <td>+{message.wa_id}</td>
                  <td>
                    <code>{messageKind(message)}</code>
                  </td>
                  <td className="message-log-content">
                    {messagePreview(message)}
                  </td>
                  <td>
                    <span className={`tag status-${message.status}`}>
                      {message.status}
                    </span>
                  </td>
                  <td className="muted">
                    <code>{message.id}</code>{" "}
                    <CopyButton
                      value={message.id}
                      aria-label={`Copy message ID ${message.id}`}
                    />
                  </td>
                </tr>
                {message.error && (
                  <tr className="request-error">
                    <td colSpan={8}>
                      <strong>
                        (#{message.error.code}) {message.error.title}
                      </strong>{" "}
                      {message.error.error_data.details}
                    </td>
                  </tr>
                )}
              </Fragment>
            ))}
          </tbody>
        </table>
      </div>
      {all.length > 0 && messages.length === 0 && (
        <p className="empty">No messages match this filter.</p>
      )}
      {all.length === 0 && (
        <p className="empty">
          No messages yet. Send one above, call the Graph API, or reply in the
          simulator.
        </p>
      )}
    </section>
  );
}
