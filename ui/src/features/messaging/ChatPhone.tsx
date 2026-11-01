import { useCredential } from "../../state/credentials";
import {
  BusinessHeader,
  ConversationList,
  MessageDay,
  MessageMeta,
  dayKey,
} from "./ChatChrome";
import { useConversationDraft } from "../../state/conversation-drafts";
import {
  MessageActions,
  ReplyQuote,
  messagePreview,
  quotedMessage,
  indexReactions,
} from "./ConversationActions";
import { InteractiveMessage } from "./InteractiveMessage";
import { HeaderLink, TemplateButtons } from "./TemplateButtons";
import { StructuredComposer, StructuredDetails } from "./StructuredMessages";
import { InboundMedia } from "../simulator/InboundMedia";
import { FlowMessage } from "../flows/FlowMessage";
import { Button } from "../../components/ui/Primitives";
import { MediaAttachment } from "./MediaAttachment";
import { Fragment, useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import type { Message, Session, Snapshot } from "../../protocol";

import { sendJson, failure } from "../../lib/api/messages";
function statusLabel(message: Message): string {
  if (message.status === "failed")
    return `Failed (#${message.error?.code ?? "unknown"})`;
  return `${message.status[0]?.toUpperCase()}${message.status.slice(1)}${message.status === "read" || message.status === "delivered" ? " ✓✓" : message.status === "sent" ? " ✓" : ""}`;
}

export function ChatPhone({
  session,
  announce = false,
  historyVersion = "",
  state,
  connected,
  prefill = "",
  initialPhoneId = "",
  mediaToken = "EMULATOR_TOKEN",
  previewMessage = null,
  onPreview = () => {},
}: {
  session: Session;
  announce?: boolean;
  historyVersion?: string;
  prefill?: string;
  initialPhoneId?: string;
  mediaToken?: string;
  previewMessage?: string | null;
  onPreview?: (id: string | null) => void;
  state: Snapshot;
  connected: boolean;
}) {
  const [showChats, setShowChats] = useState(false);
  const [selectedPhone, setSelectedPhone] = useState(initialPhoneId);
  const phone =
    state.data.phone_numbers[selectedPhone] ??
    Object.values(state.data.phone_numbers)[0];
  const [attachmentToken] = useCredential(phone?.waba_id, mediaToken);
  const messages = state.data.messages
    .filter(
      (message) =>
        message.wa_id === session.wa_id &&
        message.phone_number_id === phone?.id,
    )
    .filter(
      (message) =>
        message.direction === "inbound" ||
        message.status === "delivered" ||
        message.status === "read",
    );
  const [draft, updateDraft, clearSubmittedDraft] = useConversationDraft(
    phone?.id ?? "",
    session.wa_id,
    prefill && (!initialPhoneId || phone?.id === initialPhoneId) ? prefill : "",
  );
  const { body, reply: replySelection } = draft;
  const setBody = (body: string) => updateDraft({ body });
  const setReplySelection = (reply: typeof draft.reply) =>
    updateDraft({ reply });
  const replyTarget =
    replySelection && replySelection.phone === phone?.id
      ? messages.find(
          (message) =>
            message.id === replySelection.id &&
            message.rich?.type !== "reaction",
        )
      : undefined;
  const staleReply = replySelection !== null && !replyTarget;
  const messageIndex = new Map(
    messages.map((message) => [message.id, message]),
  );
  const reactions = indexReactions(messages, phone?.id ?? "", session.wa_id);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const tools = useRef<HTMLDivElement>(null);
  const last = messages.at(-1);
  const typing =
    connected &&
    session.online &&
    state.data.typing?.some(
      (entry) =>
        entry.phone_number_id === phone?.id && entry.wa_id === session.wa_id,
    );
  const visible = messages.filter(
    (message) => message.rich?.type !== "reaction",
  );
  const [announcement, setAnnouncement] = useState("");
  const previous = useRef<{ key: string; ids: Set<string> } | null>(null);
  useEffect(() => {
    const key = `${session.wa_id}:${phone?.id}:${historyVersion}:${announce && connected && !showChats}`;
    const ids = new Set(messages.map((message) => message.id));
    const prior = previous.current;
    if (prior?.key === key && announce && connected && !showChats) {
      const received = messages.filter(
        (message) =>
          !prior.ids.has(message.id) && message.direction === "outbound",
      );
      if (received.length)
        setAnnouncement(
          `${received.length} new ${received.length === 1 ? "message" : "messages"} from ${phone?.verified_name ?? "the business"} for ${session.name}. ${messagePreview(received.at(-1)!).slice(0, 120)}`,
        );
    } else setAnnouncement("");
    previous.current = { key, ids };
  }, [
    messages,
    announce,
    connected,
    showChats,
    historyVersion,
    phone?.id,
    phone?.verified_name,
    session.wa_id,
    session.name,
  ]);
  function choosePhone(id: string) {
    setSelectedPhone(id);
    setShowChats(false);
    setError(null);
    onPreview(null);
  }
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [last?.id, last?.status, showChats, phone?.id, typing]);
  useEffect(() => {
    const input = composer.current;
    if (input) {
      input.style.height = "auto";
      input.style.height = `${Math.min(input.scrollHeight, 120)}px`;
    }
  }, [body, showChats]);
  const enabled = connected && !pending && !!phone;
  const canRead =
    enabled &&
    session.online &&
    messages.some(
      (message) =>
        message.direction === "outbound" && message.status === "delivered",
    );
  async function action(path: string, method: string, payload: unknown) {
    setPending(true);
    setError(null);
    try {
      await sendJson(path, method, payload);
      return true;
    } catch (error) {
      setError(failure(error));
      return false;
    } finally {
      setPending(false);
    }
  }
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (staleReply) return;
    if (
      await action(`/_palomar/sessions/${session.wa_id}/messages`, "POST", {
        phone_number_id: phone?.id,
        type: "text",
        text: { body },
        ...(replyTarget ? { context: { message_id: replyTarget.id } } : {}),
      })
    ) {
      clearSubmittedDraft();
    }
  }
  return (
    <article
      className="simulator-phone-frame"
      aria-label={`${session.name}'s simulated phone`}
    >
      <p
        className="sr-only"
        role="status"
        aria-live="polite"
        aria-atomic="true"
      >
        {announcement}
      </p>
      <div className="simulator-device-label">
        <div>
          <strong>{session.name}</strong>
          <small>+{session.wa_id}</small>
        </div>
        <span
          className={`simulator-presence ${session.online ? "is-online" : ""}`}
        >
          <span className={`dot ${session.online ? "online" : ""}`} />
          {session.online ? "Online" : "Offline"}
        </span>
      </div>
      <div
        className="phone-actions"
        role="group"
        aria-label={`Simulation controls for ${session.name}`}
      >
        <Button
          disabled={!enabled}
          aria-label={`${session.online ? "Go offline" : "Go online"} as ${session.name}`}
          onClick={() =>
            void action(`/_palomar/sessions/${session.wa_id}`, "PATCH", {
              online: !session.online,
            })
          }
        >
          {session.online ? "Go offline" : "Go online"}
        </Button>
        <Button
          disabled={!canRead}
          aria-label={`Mark messages read as ${session.name}`}
          onClick={() =>
            void action(`/_palomar/sessions/${session.wa_id}/read`, "POST", {
              phone_number_id: phone?.id,
            })
          }
        >
          Mark read
        </Button>
      </div>
      <label className="conversation-choice">
        Business number
        <select
          aria-label={`Business number for ${session.name}`}
          disabled={pending || !connected}
          value={phone?.id ?? ""}
          onChange={(event) => {
            choosePhone(event.target.value);
          }}
        >
          {Object.values(state.data.phone_numbers).map((phone) => (
            <option value={phone.id} key={phone.id}>
              {state.data.wabas[phone.waba_id]?.name} ·{" "}
              {phone.waba_id.slice(-4)} · {phone.display_phone_number}
            </option>
          ))}
        </select>
      </label>
      <div className="phone">
        {showChats ? (
          <>
            <div className="chat-header chat-list-header">
              <h2>Chats</h2>
              <span className="chat-local-label">Local simulator</span>
            </div>
            <ConversationList
              state={state}
              session={session}
              selected={phone?.id}
              disabled={pending || !connected}
              choose={choosePhone}
            />
          </>
        ) : (
          <>
            <BusinessHeader
              phone={phone}
              user={session.name}
              openChats={() => {
                setShowChats(true);
                onPreview(null);
              }}
            />
            <div
              className="chat-body"
              role="log"
              aria-live="off"
              ref={scroll}
              aria-label={`${session.name}'s conversation`}
            >
              {messages.length === 0 && (
                <div className="chat-welcome">
                  <h3>Your conversation starts here</h3>
                  <p>
                    Say hello below, or send a message from the developer
                    portal.
                  </p>
                  <span className="business-chip">
                    {phone?.display_phone_number}
                  </span>
                </div>
              )}
              {visible.map((message, index) => (
                <Fragment key={message.id}>
                  {(index === 0 ||
                    dayKey(visible[index - 1]!.timestamp) !==
                      dayKey(message.timestamp)) && (
                    <MessageDay timestamp={message.timestamp} />
                  )}
                  <div
                    className={`message-bubble ${message.direction === "inbound" ? "from-user" : "from-business"}`}
                  >
                    <ReplyQuote
                      message={message}
                      parent={quotedMessage(message, messageIndex)}
                    />
                    {message.template && (
                      <>
                        <small className="template-message-label">
                          Template · {message.template.name} ·{" "}
                          {message.template.language}
                        </small>
                        {message.template.header !== null && (
                          <strong className="template-message-header">
                            {message.template.header}
                          </strong>
                        )}
                        {message.template.header_attachment?.type ===
                          "media" && (
                          <MediaAttachment
                            media={message.template.header_attachment.media}
                            token={attachmentToken}
                            available={
                              !!state.data.media[
                                message.template.header_attachment.media.id
                              ]
                            }
                            active={previewMessage === message.id}
                            disabled={!connected}
                            activate={() => onPreview(message.id)}
                          />
                        )}
                        <HeaderLink message={message} />
                      </>
                    )}
                    {message.media && (
                      <MediaAttachment
                        media={message.media}
                        token={attachmentToken}
                        available={!!state.data.media[message.media.id]}
                        active={previewMessage === message.id}
                        disabled={!connected}
                        activate={() => onPreview(message.id)}
                      />
                    )}
                    {message.body && message.rich?.type !== "interactive" && (
                      <p>{message.body}</p>
                    )}
                    <StructuredDetails message={message} />
                    <FlowMessage
                      message={message}
                      disabled={!enabled || !session.online}
                      reply={(payload) =>
                        action(
                          `/_palomar/sessions/${session.wa_id}/messages`,
                          "POST",
                          { ...payload, phone_number_id: phone?.id },
                        )
                      }
                    />
                    <InteractiveMessage
                      message={message}
                      disabled={!enabled || !session.online}
                      reply={(payload) =>
                        action(
                          `/_palomar/sessions/${session.wa_id}/messages`,
                          "POST",
                          { ...payload, phone_number_id: phone?.id },
                        )
                      }
                    />
                    {message.template?.footer != null && (
                      <small className="template-message-footer">
                        {message.template.footer}
                      </small>
                    )}
                    <TemplateButtons
                      message={message}
                      disabled={!enabled || !session.online}
                      reply={(payload) =>
                        action(
                          `/_palomar/sessions/${session.wa_id}/messages`,
                          "POST",
                          { ...payload, phone_number_id: phone?.id },
                        )
                      }
                    />
                    <MessageMeta
                      message={message}
                      label={statusLabel(message)}
                    />
                    <MessageActions
                      message={message}
                      reactions={reactions.get(message.id) ?? new Map()}
                      disabled={!enabled || !session.online}
                      onReply={() => {
                        if (phone)
                          setReplySelection({
                            phone: phone.id,
                            id: message.id,
                          });
                        composer.current?.focus();
                      }}
                      onReaction={(emoji) => {
                        void action(
                          `/_palomar/sessions/${session.wa_id}/messages`,
                          "POST",
                          {
                            phone_number_id: phone?.id,
                            type: "reaction",
                            reaction: { message_id: message.id, emoji },
                          },
                        );
                      }}
                    />
                    {message.error && (
                      <small className="action-error">
                        {message.error.title}
                      </small>
                    )}
                  </div>
                </Fragment>
              ))}
              {/* The live region stays mounted so its text change is announced. */}
              <p className="sr-only" role="status">
                {typing
                  ? `${phone?.verified_name ?? "Business"} is typing`
                  : ""}
              </p>
              {typing && (
                <div className="typing-indicator" aria-hidden="true">
                  ● ● ●
                </div>
              )}
            </div>
            {phone &&
              state.data.blocked_users[phone.id]?.includes(session.wa_id) && (
                <p className="phone-error" role="status">
                  Blocked by this business number. Your messages are stored
                  locally without webhook delivery.
                </p>
              )}
            {error && (
              <p className="phone-error" role="alert">
                {error}
              </p>
            )}
            {replySelection && (
              <div className="reply-selection" role="status">
                <small>Replying to</small>
                <p>
                  {replyTarget
                    ? messagePreview(replyTarget)
                    : "This message is no longer available. Cancel this reply to continue."}
                </p>
                <button
                  onClick={() => setReplySelection(null)}
                  disabled={pending}
                >
                  Cancel reply
                </button>
              </div>
            )}
            <form
              className="composer"
              onSubmit={(event) => void submit(event)}
              aria-label={`${session.name}'s message composer`}
            >
              <div className="composer-input">
                <textarea
                  ref={composer}
                  aria-label={`Message from ${session.name}`}
                  placeholder={
                    session.online ? "Type a message…" : "Go online to send"
                  }
                  value={body}
                  onChange={(event) => setBody(event.target.value)}
                  onKeyDown={(event) => {
                    if (
                      event.key === "Enter" &&
                      !event.shiftKey &&
                      !event.nativeEvent.isComposing
                    ) {
                      event.preventDefault();
                      if (
                        enabled &&
                        session.online &&
                        body.trim() &&
                        !staleReply
                      )
                        event.currentTarget.form?.requestSubmit();
                    }
                  }}
                  maxLength={4096}
                  rows={1}
                  disabled={!enabled || !session.online}
                />
                <button
                  type="button"
                  className="attach-button"
                  aria-label={`Attach media as ${session.name}`}
                  disabled={!enabled || !session.online || !phone}
                  onClick={() => {
                    const panel =
                      tools.current?.querySelector<HTMLDetailsElement>(
                        ".inbound-media",
                      );
                    if (panel) {
                      panel.open = true;
                      panel.scrollIntoView({ block: "nearest" });
                      panel.querySelector<HTMLSelectElement>("select")?.focus();
                    }
                  }}
                >
                  <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.8"
                    aria-hidden="true"
                  >
                    <path d="m20 11-8 8a5 5 0 0 1-7-7l9-9a3 3 0 0 1 4 4l-9 9a1 1 0 0 1-2-2l8-8" />
                  </svg>
                </button>
              </div>
              <button
                disabled={
                  !enabled || !session.online || !body.trim() || staleReply
                }
                aria-label={`Send as ${session.name}`}
              >
                <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                  <path d="m3 3 19 9-19 9 4-9-4-9Zm5 8-1-4 10 5-10 5 1-4h5v-2H8Z" />
                </svg>
              </button>
            </form>
          </>
        )}
      </div>
      <div className="simulator-message-tools" ref={tools}>
        {phone && (
          <StructuredComposer
            disabled={!enabled || !session.online}
            send={(payload) =>
              action(`/_palomar/sessions/${session.wa_id}/messages`, "POST", {
                ...payload,
                phone_number_id: phone.id,
              })
            }
          />
        )}
        {phone && (
          <InboundMedia
            state={state}
            phone={phone.id}
            recipient={session.wa_id}
            disabled={!enabled || !session.online}
            send={(payload) =>
              action(
                `/_palomar/sessions/${session.wa_id}/messages`,
                "POST",
                payload,
              )
            }
          />
        )}
      </div>
    </article>
  );
}
