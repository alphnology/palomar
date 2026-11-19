import type { Session, Snapshot } from "../../protocol";
import { messageDate } from "../messaging/ChatChrome";
import { Link, portalHref } from "../../app/router";

export interface ConversationSummary {
  phoneId: string;
  wabaId: string;
  business: string;
  number: string;
  fromBusiness: number;
  fromUser: number;
  failed: number;
  last: Date | null;
  blocked: boolean;
}

/** One row per business number this user has messages with, latest first. */
export function conversationSummaries(
  state: Snapshot,
  waId: string,
): ConversationSummary[] {
  const rows = new Map<string, ConversationSummary>();
  for (const message of state.data.messages) {
    if (message.wa_id !== waId || message.rich?.type === "reaction") continue;
    const phone = state.data.phone_numbers[message.phone_number_id];
    if (!phone) continue;
    const row = rows.get(phone.id) ?? {
      phoneId: phone.id,
      wabaId: phone.waba_id,
      business: phone.verified_name,
      number: phone.display_phone_number,
      fromBusiness: 0,
      fromUser: 0,
      failed: 0,
      last: null,
      blocked: !!state.data.blocked_users[phone.id]?.includes(waId),
    };
    if (message.direction === "outbound") row.fromBusiness++;
    else row.fromUser++;
    if (message.status === "failed") row.failed++;
    const at = messageDate(message.timestamp);
    if (at && (!row.last || at > row.last)) row.last = at;
    rows.set(phone.id, row);
  }
  return [...rows.values()].sort(
    (a, b) => (b.last?.getTime() ?? 0) - (a.last?.getTime() ?? 0),
  );
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/**
 * Sits beside a focused phone on wide screens: who the user is and which
 * business numbers they talk to, from the live state the phone already shows.
 */
export function ConversationDetails({
  session,
  state,
}: {
  session: Session;
  state: Snapshot;
}) {
  const rows = conversationSummaries(state, session.wa_id);
  return (
    <aside
      className="panel conversation-details"
      aria-label={`${session.name}'s conversations`}
    >
      <div className="conversation-details-who">
        <span className="avatar" aria-hidden="true">
          {session.name.slice(0, 1)}
        </span>
        <div>
          <h2>{session.name}</h2>
          <p className="muted">+{session.wa_id}</p>
        </div>
        <span className={`tag ${session.online ? "online" : ""}`}>
          {session.online ? "Online" : "Offline"}
        </span>
      </div>
      {!session.online && (
        <p className="muted">
          Messages to {session.name} wait until they come back online.
        </p>
      )}
      <h3>Conversations</h3>
      {rows.length === 0 ? (
        <p className="muted">
          No messages yet. Say hello from the phone, or send one from the
          portal.
        </p>
      ) : (
        <ul>
          {rows.map((row) => (
            <li key={row.phoneId}>
              <strong>{row.business}</strong>
              <small>{row.number}</small>
              <span>
                {plural(row.fromBusiness, "message")} from the business ·{" "}
                {plural(row.fromUser, "message")} from {session.name}
              </span>
              {row.last && (
                <small>
                  Last message{" "}
                  <time dateTime={row.last.toISOString()}>
                    {row.last.toLocaleString(undefined, {
                      dateStyle: "medium",
                      timeStyle: "short",
                    })}
                  </time>
                </small>
              )}
              {row.failed > 0 && (
                <small className="conversation-details-failed">
                  {plural(row.failed, "message")} failed
                </small>
              )}
              {row.blocked && (
                <small className="conversation-details-failed">
                  Blocked by this business number
                </small>
              )}
              <Link href={portalHref(row.wabaId, "messages")}>
                See messages in the portal
              </Link>
            </li>
          ))}
        </ul>
      )}
    </aside>
  );
}
