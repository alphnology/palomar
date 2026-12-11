import { useState } from "react";
import type { ReactNode } from "react";
import { PAGE_SIZE, ShowMore } from "../../components/ui/Primitives";
import type {
  Message,
  PhoneNumber,
  Session,
  Snapshot,
} from "../../lib/protocol";
export function messageDate(timestamp: string): Date | null {
  if (!/^\d+$/.test(timestamp)) return null;
  const value = new Date(Number(timestamp) * 1000);
  return Number.isFinite(value.getTime()) ? value : null;
}
export function dayKey(timestamp: string): string {
  const value = messageDate(timestamp);
  return value
    ? `${value.getFullYear()}-${value.getMonth()}-${value.getDate()}`
    : "unknown";
}
export function MessageDay({ timestamp }: { timestamp: string }) {
  const value = messageDate(timestamp);
  return (
    <div className="chat-date">
      {value
        ? value.toLocaleDateString(undefined, {
            day: "numeric",
            month: "short",
            year: "numeric",
          })
        : "Date unavailable"}
    </div>
  );
}
export function MessageMeta({
  message,
  label,
}: {
  message: Message;
  label: string;
}) {
  const value = messageDate(message.timestamp);
  return (
    <span className={`message-status status-${message.status}`}>
      {value && (
        <time dateTime={value.toISOString()}>
          {value.toLocaleTimeString(undefined, {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          })}
        </time>
      )}
      <span className="sr-only">{label}</span>
      {message.direction === "inbound" && (
        <svg
          className="delivery-ticks"
          width="18"
          height="14"
          viewBox="0 0 20 14"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          aria-hidden="true"
        >
          <path d="m2 7 3 3 8-8" />
          {["delivered", "read", "played"].includes(message.status) && (
            <path d="m9 9 2 2 8-8" />
          )}
        </svg>
      )}
    </span>
  );
}
/** WhatsApp's chat-list time: the clock for today, the date otherwise. */
export function chatTime(timestamp: string, now = new Date()): string {
  const value = messageDate(timestamp);
  if (!value) return "";
  return dayKey(timestamp) === dayKey(String(Math.floor(now.getTime() / 1000)))
    ? value.toLocaleTimeString(undefined, {
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      })
    : value.toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
/** A search box helps once the chats no longer fit on one phone screen. */
const CHAT_SEARCH_THRESHOLD = 8;
export function ConversationList({
  state,
  session,
  selected,
  disabled,
  choose,
  scope,
}: {
  state: Snapshot;
  session: Session;
  selected: string | undefined;
  disabled: boolean;
  choose: (id: string) => void;
  /** Business numbers to list; every number on the instance when omitted. */
  scope?: PhoneNumber[];
}) {
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const phones = scope ?? Object.values(state.data.phone_numbers);
  // One pass over the history: the last message this user can see from each number,
  // and where it sits, so recent chats come first like WhatsApp's chat list.
  const latest = new Map<string, { message: Message; order: number }>();
  state.data.messages.forEach((message, order) => {
    if (
      message.wa_id === session.wa_id &&
      message.rich?.type !== "reaction" &&
      (message.direction === "inbound" ||
        ["delivered", "read", "played"].includes(message.status))
    )
      latest.set(message.phone_number_id, { message, order });
  });
  const searchable = phones.length > CHAT_SEARCH_THRESHOLD;
  const query = searchable ? search.trim().toLowerCase() : "";
  const listed = phones
    .filter((phone) =>
      `${phone.verified_name} ${phone.display_phone_number} ${state.data.wabas[phone.waba_id]?.name ?? ""}`
        .toLowerCase()
        .includes(query),
    )
    .map((phone, index) => ({ phone, index, last: latest.get(phone.id) }))
    .sort(
      (a, b) =>
        (b.last?.order ?? -1) - (a.last?.order ?? -1) || a.index - b.index,
    );
  return (
    <div
      role="group"
      className="whatsapp-chat-list"
      aria-label={`Chats for ${session.name}`}
    >
      {searchable && (
        <label className="chat-search">
          <span className="sr-only">Search chats for {session.name}</span>
          <input
            type="search"
            placeholder="Search business or number"
            value={search}
            disabled={disabled}
            onChange={(event) => {
              setSearch(event.target.value);
              setLimit(PAGE_SIZE);
            }}
          />
        </label>
      )}
      {listed.slice(0, limit).map(({ phone, last }) => (
        <button
          className="whatsapp-chat-row"
          key={phone.id}
          disabled={disabled}
          aria-current={phone.id === selected ? "true" : undefined}
          onClick={() => choose(phone.id)}
        >
          <span className="avatar">
            {phone.verified_name.slice(0, 2).toUpperCase()}
          </span>
          <span>
            <span className="chat-row-title">
              <strong>{phone.verified_name}</strong>
              {last && (
                <time className="chat-row-time">
                  {chatTime(last.message.timestamp)}
                </time>
              )}
            </span>
            <span className="chat-row-preview">
              {last
                ? last.message.body || last.message.media?.filename || "Message"
                : "Start a conversation"}
            </span>
            <small>
              {state.data.wabas[phone.waba_id]?.name} ·{" "}
              {phone.display_phone_number}
            </small>
          </span>
        </button>
      ))}
      <ShowMore
        shown={Math.min(limit, listed.length)}
        total={listed.length}
        noun="chats"
        onMore={() => setLimit(limit + PAGE_SIZE)}
      />
      {query && listed.length === 0 && (
        <p className="empty">No chats match “{search.trim()}”.</p>
      )}
      {phones.length === 0 && (
        <p className="empty">
          Add a business number in the portal to start a chat.
        </p>
      )}
    </div>
  );
}
export function BusinessHeader({
  phone,
  user,
  openChats,
  children,
}: {
  phone: PhoneNumber | undefined;
  user: string;
  /** Shows a back arrow to the chat list; the browser view keeps both visible. */
  openChats?: () => void;
  /** Actions shown at the end of the header. */
  children?: ReactNode;
}) {
  return (
    <div className="chat-header">
      {openChats && (
        <button
          className="chat-back"
          aria-label={`Open chats for ${user}`}
          onClick={openChats}
        >
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            aria-hidden="true"
          >
            <path d="m14 6-6 6 6 6 M8 12h13" />
          </svg>
        </button>
      )}
      <span className="avatar">
        {phone?.verified_name.slice(0, 2).toUpperCase() ?? "?"}
      </span>
      <div className="chat-business">
        <h2>{phone?.verified_name ?? "Choose a business"}</h2>
        <p>{phone?.display_phone_number ?? "No business number available"}</p>
      </div>
      {children && <div className="chat-header-actions">{children}</div>}
    </div>
  );
}
