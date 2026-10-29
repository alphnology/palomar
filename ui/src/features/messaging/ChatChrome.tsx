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
          {(message.status === "read" || message.status === "delivered") && (
            <path d="m9 9 2 2 8-8" />
          )}
        </svg>
      )}
    </span>
  );
}
export function ConversationList({
  state,
  session,
  selected,
  disabled,
  choose,
}: {
  state: Snapshot;
  session: Session;
  selected: string | undefined;
  disabled: boolean;
  choose: (id: string) => void;
}) {
  return (
    <div
      role="group"
      className="whatsapp-chat-list"
      aria-label={`Chats for ${session.name}`}
    >
      {Object.values(state.data.phone_numbers).map((phone) => {
        const last = state.data.messages
          .filter(
            (message) =>
              message.wa_id === session.wa_id &&
              message.phone_number_id === phone.id &&
              message.rich?.type !== "reaction" &&
              (message.direction === "inbound" ||
                ["delivered", "read"].includes(message.status)),
          )
          .at(-1);
        return (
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
              <strong>{phone.verified_name}</strong>
              <span className="chat-row-preview">
                {last
                  ? last.body || last.media?.filename || "Message"
                  : "Start a conversation"}
              </span>
              <small>
                {state.data.wabas[phone.waba_id]?.name} ·{" "}
                {phone.display_phone_number}
              </small>
            </span>
          </button>
        );
      })}
      {Object.keys(state.data.phone_numbers).length === 0 && (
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
}: {
  phone: PhoneNumber | undefined;
  user: string;
  openChats: () => void;
}) {
  return (
    <div className="chat-header">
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
      <span className="avatar">
        {phone?.verified_name.slice(0, 2).toUpperCase() ?? "?"}
      </span>
      <div className="chat-business">
        <h2>{phone?.verified_name ?? "Choose a business"}</h2>
        <p>{phone?.display_phone_number ?? "No business number available"}</p>
      </div>
    </div>
  );
}
