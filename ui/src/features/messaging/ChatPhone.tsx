import { isDelivered } from "../../lib/protocol/messages";
import { LongSelect } from "../../components/ui/LongSelect";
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
import { WhatsAppText } from "./WhatsAppText";
import { PartsBelow, hasPartsBelow } from "./ChatCards";
import { CommandMenu, IceBreakers } from "./Automation";
import {
  HeaderLink,
  OfferDetails,
  TapTargets,
  TemplateButtons,
  TemplateCarousel,
} from "./TemplateButtons";
import { StructuredComposer, StructuredDetails } from "./StructuredMessages";
import { AudioRecorder } from "../simulator/AudioRecorder";
import { InboundMedia } from "../simulator/InboundMedia";
import { CallControl } from "../simulator/CallControl";
import { FlowMessage } from "../flows/FlowMessage";
import { Button, CopyButton } from "../../components/ui/Primitives";
import { userChatHref } from "../../app/router";
import { MediaAttachment } from "./MediaAttachment";
import { canReportPlayback, useVoicePlayback } from "./useVoicePlayback";
import { Fragment, useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import type { Message, PhoneNumber, Session, Snapshot } from "../../protocol";

import { sendJson, failure, resultId } from "../../lib/api/messages";
import { readJson, request } from "../../lib/api/client";
import { mediaKind, mediaSendPayload } from "../media/MediaSender";
// The media types Palomar validates, matching what WhatsApp lets users send.
const MEDIA_ACCEPT = [
  "image/jpeg",
  "image/png",
  "image/webp",
  "audio/aac",
  "audio/amr",
  "audio/mpeg",
  "audio/mp4",
  "audio/ogg",
  "video/mp4",
  "video/3gpp",
  "text/plain",
  "application/pdf",
  "application/msword",
  "application/vnd.ms-excel",
  "application/vnd.ms-powerpoint",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  "application/vnd.openxmlformats-officedocument.presentationml.presentation",
].join(",");
function statusLabel(message: Message): string {
  if (message.status === "failed")
    return `Failed (#${message.error?.code ?? "unknown"})`;
  return `${message.status[0]?.toUpperCase()}${message.status.slice(1)}${isDelivered(message.status) ? " ✓✓" : message.status === "sent" ? " ✓" : ""}`;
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
  previewMessage: sharedPreview = null,
  onPreview: shareOnPreview,
  variant = "frame",
  scope,
  onPhoneChange,
}: {
  session: Session;
  announce?: boolean;
  historyVersion?: string;
  prefill?: string;
  initialPhoneId?: string;
  mediaToken?: string;
  /** With `onPreview`, the open attachment preview is shared with other phones. */
  previewMessage?: string | null;
  onPreview?: (id: string | null) => void;
  state: Snapshot;
  connected: boolean;
  /**
   * `frame` is the simulator's phone with emulator controls around it; `web` is a
   * WhatsApp Web style two-pane chat; `mobile` is the bare full-screen phone.
   */
  variant?: "frame" | "web" | "mobile";
  /** Business numbers this user can chat with; every number when omitted. */
  scope?: PhoneNumber[];
  onPhoneChange?: (id: string) => void;
}) {
  // A phone on its own keeps its open attachment preview itself.
  const [ownPreview, setOwnPreview] = useState<string | null>(null);
  const previewMessage = shareOnPreview ? sharedPreview : ownPreview;
  const onPreview = shareOnPreview ?? setOwnPreview;
  // History replacement invalidates loaded blobs even when message IDs are reused.
  useEffect(() => {
    onPreview(null);
  }, [historyVersion, onPreview]);
  const pool = scope ?? Object.values(state.data.phone_numbers);
  const [showChats, setShowChats] = useState(
    variant === "mobile" && !pool.some((phone) => phone.id === initialPhoneId),
  );
  const [selectedPhone, setSelectedPhone] = useState(initialPhoneId);
  const chosen = pool.find((phone) => phone.id === selectedPhone);
  const phone = chosen ?? pool[0];
  // The browser view shows the list beside the chat and opens no chat until one is chosen.
  const conversationOpen = variant === "web" ? !!chosen : !showChats;
  // The element an open Flow renders into (see FlowMessage).
  const [flowSurface, setFlowSurface] = useState<HTMLElement | null>(null);
  const [attachmentToken] = useCredential(phone?.waba_id, mediaToken);
  const messages = state.data.messages
    .filter(
      (message) =>
        message.wa_id === session.wa_id &&
        message.phone_number_id === phone?.id,
    )
    .filter(
      (message) =>
        message.direction === "inbound" || isDelivered(message.status),
    );
  // A wa.me/QR link with pre-filled text opened this chat; WhatsApp then
  // dismisses the ice breakers.
  const prefilled =
    !!prefill && (!initialPhoneId || phone?.id === initialPhoneId);
  const [draft, updateDraft, clearSubmittedDraft] = useConversationDraft(
    phone?.id ?? "",
    session.wa_id,
    prefilled ? prefill : "",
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
  const automation = phone
    ? state.data.phone_settings[phone.id]?.conversational_automation
    : undefined;
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const picker = useRef<HTMLInputElement>(null);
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
  // Alternates a trailing space so identical consecutive texts still change
  // the live region and are announced again.
  const announcementParity = useRef(false);
  const previous = useRef<{ key: string; ids: Set<string> } | null>(null);
  useEffect(() => {
    const key = `${session.wa_id}:${phone?.id}:${historyVersion}:${announce && connected && conversationOpen}`;
    const ids = new Set(messages.map((message) => message.id));
    const prior = previous.current;
    if (prior?.key === key && announce && connected && conversationOpen) {
      const received = messages.filter(
        (message) =>
          !prior.ids.has(message.id) && message.direction === "outbound",
      );
      if (received.length) {
        announcementParity.current = !announcementParity.current;
        setAnnouncement(
          `${received.length} new ${received.length === 1 ? "message" : "messages"} from ${phone?.verified_name ?? "the business"} for ${session.name}. ${messagePreview(received.at(-1)!).slice(0, 120)}${announcementParity.current ? "\u00a0" : ""}`,
        );
      }
    } else setAnnouncement("");
    previous.current = { key, ids };
  }, [
    messages,
    announce,
    connected,
    conversationOpen,
    historyVersion,
    phone?.id,
    phone?.verified_name,
    session.wa_id,
    session.name,
  ]);
  function choosePhone(id: string) {
    setSelectedPhone(id);
    onPhoneChange?.(id);
    setShowChats(false);
    setError(null);
    onPreview(null);
  }
  // Follow new messages only while the reader is at the bottom, so scrolling
  // up to read history is not interrupted; the user's own sends follow too.
  // Nothing moves while the reader points at a message or has its menu open,
  // so the menu stays under the pointer; a jump button offers what arrived.
  const pinned = useRef(true);
  const acted = useRef(false);
  const followed = useRef<string | undefined>(undefined);
  const [unseen, setUnseen] = useState(false);
  const lastShown = visible.at(-1);
  useEffect(() => {
    pinned.current = true;
    acted.current = false;
    setUnseen(false);
  }, [showChats, phone?.id]);
  useEffect(() => {
    const body = scroll.current;
    if (!body) return;
    const ownSend =
      last?.direction === "inbound" && last.rich?.type !== "reaction";
    // After the user acts, the answers that follow come into view as on
    // WhatsApp, even under a resting pointer; an open menu still holds.
    if (ownSend) acted.current = true;
    const holding = acted.current
      ? !!body.querySelector(".message-actions[open]")
      : !!body.querySelector(".message-actions[open], .message-bubble:hover");
    if ((pinned.current || ownSend) && !holding) {
      body.scrollTop = body.scrollHeight;
      followed.current = lastShown?.id;
      setUnseen(false);
    } else if (lastShown && lastShown.id !== followed.current) setUnseen(true);
  }, [
    last?.id,
    last?.status,
    last?.direction,
    last?.rich?.type,
    lastShown?.id,
    showChats,
    phone?.id,
    typing,
  ]);
  function jumpToLatest() {
    const body = scroll.current;
    if (body) body.scrollTop = body.scrollHeight;
    pinned.current = true;
    followed.current = lastShown?.id;
    setUnseen(false);
    // The button unmounts itself; keep keyboard focus in the chat.
    composer.current?.focus();
  }
  // Switching between the chat list and a chat unmounts the focused control,
  // so move focus into the view that replaced it.
  const frame = useRef<HTMLElement>(null);
  const viewChanged = useRef(false);
  useEffect(() => {
    if (!viewChanged.current) return;
    viewChanged.current = false;
    const root = frame.current;
    if (!root) return;
    const target = showChats
      ? (root.querySelector<HTMLButtonElement>(
          ".whatsapp-chat-row[aria-current='true']",
        ) ?? root.querySelector<HTMLButtonElement>(".whatsapp-chat-row"))
      : composer.current && !composer.current.disabled
        ? composer.current
        : root.querySelector<HTMLButtonElement>(".chat-back");
    target?.focus();
  }, [showChats, phone?.id]);
  useEffect(() => {
    const input = composer.current;
    if (input) {
      input.style.height = "auto";
      input.style.height = `${Math.min(input.scrollHeight, 120)}px`;
    }
  }, [body, showChats]);
  // Controls stay enabled while a request is pending: disabling the focused
  // element would drop keyboard focus to the page body on every send.
  const ready = connected && !!phone;
  const playback = useVoicePlayback(
    phone?.id ?? "",
    session.wa_id,
    historyVersion,
    ready && session.online,
    messages,
  );
  const enabled = ready && !pending;
  const canRead =
    ready &&
    session.online &&
    messages.some(
      (message) =>
        message.direction === "outbound" && message.status === "delivered",
    );
  // A late failure from a previous business number must not appear on the
  // chat the user has since switched to.
  const currentPhone = useRef(phone?.id);
  currentPhone.current = phone?.id;
  const inFlight = useRef(false);
  async function action(path: string, method: string, payload: unknown) {
    if (inFlight.current) return false;
    inFlight.current = true;
    const owner = phone?.id;
    setPending(true);
    setError(null);
    try {
      await sendJson(path, method, payload);
      return true;
    } catch (error) {
      if (currentPhone.current === owner) setError(failure(error));
      return false;
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }
  // Tapping a call button calls the business; the call carries the button's payload.
  const callFrom = (messageId: string) =>
    action(`/_palomar/sessions/${session.wa_id}/calls`, "POST", {
      phone_number_id: phone?.id,
      message_id: messageId,
    });
  const attachmentScope = `${phone?.waba_id}:${phone?.id}:${session.wa_id}:${historyVersion}`;
  const currentAttachmentScope = useRef(attachmentScope);
  currentAttachmentScope.current = attachmentScope;
  const uploadJob = useRef<AbortController | null>(null);
  useEffect(() => () => uploadJob.current?.abort(), [attachmentScope]);
  // A file picked with the paperclip is stored for the business number, then sent
  // as this user's media message, as WhatsApp does when a user shares a file.
  async function attach(
    file: File,
    voice?: boolean,
    cancelled?: AbortSignal,
  ): Promise<boolean> {
    if (inFlight.current || !phone) return false;
    inFlight.current = true;
    const owner = phone.id;
    const scope = attachmentScope;
    const controller = new AbortController();
    uploadJob.current = controller;
    const signal = cancelled
      ? AbortSignal.any([cancelled, controller.signal])
      : controller.signal;
    setPending(true);
    setError(null);
    try {
      const kind = mediaKind(file.type);
      if (!kind)
        throw new Error(
          `${file.name} is not a media type WhatsApp accepts. Choose an image, video, audio, sticker, or document.`,
        );
      const form = new FormData();
      form.set("file", file);
      const id = resultId(
        await readJson(
          await request(
            `/_palomar/media?phone_number_id=${encodeURIComponent(owner)}`,
            { method: "POST", body: form, signal },
          ),
        ),
      );
      if (!id) throw new Error("The emulator returned no media ID.");
      if (signal.aborted || currentAttachmentScope.current !== scope)
        return false;
      await readJson(
        await request(`/_palomar/sessions/${session.wa_id}/messages`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          signal,
          body: JSON.stringify({
            ...mediaSendPayload(kind, id, session.wa_id, "", ""),
            ...(voice !== undefined && kind === "audio"
              ? { audio: { id, voice } }
              : {}),
            phone_number_id: owner,
          }),
        }),
      );
      return !signal.aborted && currentAttachmentScope.current === scope;
    } catch (error) {
      if (!signal.aborted && currentAttachmentScope.current === scope)
        setError(failure(error));
      return false;
    } finally {
      if (uploadJob.current === controller) uploadJob.current = null;
      inFlight.current = false;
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
      // Clicking Send disables it once the box is empty; keep typing flow.
      composer.current?.focus();
    }
  }
  const markRead = (
    <Button
      disabled={!canRead}
      aria-label={`Mark messages read as ${session.name}`}
      onClick={() =>
        void action(`/_palomar/sessions/${session.wa_id}/read`, "POST", {
          phone_number_id: phone?.id,
        }).then((ok) => {
          // The button disables itself once nothing is left to read.
          if (ok) composer.current?.focus();
        })
      }
    >
      Mark read
    </Button>
  );
  const chatList = (
    <>
      <div className="chat-header chat-list-header">
        <h2>Chats</h2>
        <span className="chat-local-label">Local simulator</span>
      </div>
      <ConversationList
        state={state}
        session={session}
        scope={scope}
        selected={variant === "web" ? chosen?.id : phone?.id}
        disabled={pending || !connected}
        choose={(id) => {
          viewChanged.current = true;
          choosePhone(id);
        }}
      />
    </>
  );
  const conversation = (
    <>
      <BusinessHeader
        phone={phone}
        user={session.name}
        openChats={
          variant === "web"
            ? undefined
            : () => {
                viewChanged.current = true;
                setShowChats(true);
                onPreview(null);
              }
        }
      >
        <CallControl
          state={state}
          session={session}
          phone={phone}
          disabled={!ready}
          action={action}
        />
        {variant !== "frame" && markRead}
      </BusinessHeader>
      <div
        className="chat-body"
        role="log"
        aria-live="off"
        ref={scroll}
        onScroll={(event) => {
          const body = event.currentTarget;
          pinned.current =
            body.scrollHeight - body.scrollTop - body.clientHeight < 48;
          if (!pinned.current) acted.current = false;
          if (pinned.current) {
            followed.current = lastShown?.id;
            setUnseen(false);
          }
        }}
        aria-label={`${session.name}'s conversation`}
      >
        {messages.length === 0 && (
          <div className="chat-welcome">
            <h3>Your conversation starts here</h3>
            <p>Say hello below, or send a message from the developer portal.</p>
            <span className="business-chip">{phone?.display_phone_number}</span>
            <IceBreakers
              prompts={prefilled ? [] : (automation?.prompts ?? [])}
              disabled={!enabled || !session.online}
              send={(text) =>
                void action(
                  `/_palomar/sessions/${session.wa_id}/messages`,
                  "POST",
                  {
                    phone_number_id: phone?.id,
                    type: "text",
                    text: { body: text },
                  },
                )
              }
            />
          </div>
        )}
        {visible.map((message, index) => (
          <Fragment key={message.id}>
            {(index === 0 ||
              dayKey(visible[index - 1]!.timestamp) !==
                dayKey(message.timestamp)) && (
              <MessageDay timestamp={message.timestamp} />
            )}
            {/* Reply buttons and carousel cards hang under the bubble; the group
                gives them the bubble's width. Without them it lays nothing out. */}
            <div
              className={
                hasPartsBelow(message) ? "wa-message-group" : "wa-message-solo"
              }
            >
              <div
                className={`message-bubble ${message.direction === "inbound" ? "from-user" : "from-business"}`}
              >
                <ReplyQuote
                  business={phone?.verified_name}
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
                    {message.template.header_attachment?.type === "media" && (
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
                        deactivate={() => onPreview(null)}
                      />
                    )}
                    <HeaderLink message={message} />
                    <OfferDetails message={message} />
                  </>
                )}
                {message.media && (
                  <MediaAttachment
                    onPlaying={
                      canReportPlayback(message)
                        ? () => {
                            void playback.report(message);
                          }
                        : undefined
                    }
                    playbackError={
                      message.status === "played"
                        ? undefined
                        : playback.error(message.id)
                    }
                    retryPlayback={
                      ready && session.online && canReportPlayback(message)
                        ? () => {
                            void playback.report(message, true);
                          }
                        : undefined
                    }
                    media={message.media}
                    token={attachmentToken}
                    available={!!state.data.media[message.media.id]}
                    active={previewMessage === message.id}
                    disabled={!connected}
                    activate={() => onPreview(message.id)}
                    deactivate={() => onPreview(null)}
                  />
                )}
                {message.body &&
                  message.rich?.type !== "interactive" &&
                  // Locations and contacts draw cards; their body is only a summary.
                  message.rich?.type !== "location" &&
                  message.rich?.type !== "contacts" &&
                  message.rich?.type !== "contact_share" &&
                  // A Flow response's body is Meta's fixed "Sent"; its card says it better.
                  message.rich?.type !== "nfm_reply" && (
                    <WhatsAppText text={message.body} />
                  )}
                <StructuredDetails
                  userName={session.name}
                  message={message}
                  parent={quotedMessage(message, messageIndex)}
                />
                <FlowMessage
                  message={message}
                  disabled={!ready || !session.online}
                  business={phone?.verified_name}
                  surface={flowSurface}
                  // Throw instead of setting the phone error: the Flow
                  // dialog is modal, so it must show the failure itself.
                  reply={async (payload) => {
                    try {
                      await sendJson(
                        `/_palomar/sessions/${session.wa_id}/messages`,
                        "POST",
                        { ...payload, phone_number_id: phone?.id },
                      );
                      return true;
                    } catch (error) {
                      throw new Error(failure(error));
                    }
                  }}
                />
                <InteractiveMessage
                  call={callFrom}
                  token={attachmentToken}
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
                <TemplateCarousel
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
                <TapTargets message={message} />
                {message.template?.footer != null && (
                  <small className="template-message-footer">
                    {message.template.footer}
                  </small>
                )}
                <TemplateButtons
                  call={callFrom}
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
                <MessageMeta message={message} label={statusLabel(message)} />
                <MessageActions
                  message={message}
                  reactions={reactions.get(message.id) ?? new Map()}
                  disabled={!ready || !session.online}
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
                  <small className="action-error">{message.error.title}</small>
                )}
              </div>
              {hasPartsBelow(message) && (
                <PartsBelow
                  message={message}
                  token={attachmentToken}
                  disabled={!enabled || !session.online}
                  reply={(payload) =>
                    action(
                      `/_palomar/sessions/${session.wa_id}/messages`,
                      "POST",
                      { ...payload, phone_number_id: phone?.id },
                    )
                  }
                />
              )}
            </div>
          </Fragment>
        ))}
        {/* The live region stays mounted so its text change is announced. */}
        <p className="sr-only" role="status">
          {typing ? `${phone?.verified_name ?? "Business"} is typing` : ""}
        </p>
        {typing && (
          <div className="typing-indicator" aria-hidden="true">
            ● ● ●
          </div>
        )}
        {unseen && (
          <button type="button" className="chat-jump" onClick={jumpToLatest}>
            New messages
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              aria-hidden="true"
            >
              <path d="m6 9 6 6 6-6" />
            </svg>
          </button>
        )}
      </div>
      {phone && state.data.blocked_users[phone.id]?.includes(session.wa_id) && (
        <p className="phone-error" role="status">
          Blocked by this business number. Your messages are stored locally
          without webhook delivery.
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
          <button onClick={() => setReplySelection(null)} disabled={pending}>
            Cancel reply
          </button>
        </div>
      )}
      {session.online && (
        <CommandMenu
          commands={automation?.commands ?? []}
          draft={body}
          choose={(command) => {
            setBody(`/${command.command_name} `);
            composer.current?.focus();
          }}
        />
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
              !session.online
                ? "Go online to send"
                : automation?.commands.length
                  ? "Type a message, or / for commands"
                  : "Type a message…"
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
                if (enabled && session.online && body.trim() && !staleReply)
                  event.currentTarget.form?.requestSubmit();
              }
            }}
            maxLength={4096}
            rows={1}
            aria-busy={pending || undefined}
            disabled={!ready || !session.online}
          />
          <button
            type="button"
            className="attach-button"
            aria-label={`Attach media as ${session.name}`}
            disabled={!enabled || !session.online || !phone}
            onClick={() => picker.current?.click()}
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
          <input
            ref={picker}
            type="file"
            hidden
            tabIndex={-1}
            aria-label={`File to send as ${session.name}`}
            accept={MEDIA_ACCEPT}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (file) void attach(file);
            }}
          />
        </div>
        <button
          disabled={!ready || !session.online || !body.trim() || staleReply}
          aria-label={`Send as ${session.name}`}
        >
          <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="m3 3 19 9-19 9 4-9-4-9Zm5 8-1-4 10 5-10 5 1-4h5v-2H8Z" />
          </svg>
        </button>
      </form>
      {ready && session.online && phone && (
        <AudioRecorder key={attachmentScope} disabled={pending} send={attach} />
      )}
    </>
  );
  if (variant === "web")
    return (
      <article
        ref={frame}
        className="whatsapp-web"
        aria-label={`${session.name}'s WhatsApp`}
      >
        <p
          className="sr-only"
          role="status"
          aria-live="polite"
          aria-atomic="true"
        >
          {announcement}
        </p>
        <aside className="web-sidebar">{chatList}</aside>
        <section className="web-conversation phone">
          {conversationOpen ? (
            conversation
          ) : (
            <div className="web-placeholder">
              <h2>Choose a chat to start</h2>
              <p>
                Pick a business on the left to read its messages and reply as{" "}
                {session.name}.
              </p>
            </div>
          )}
        </section>
        <aside className="web-flow-panel" ref={setFlowSurface} />
      </article>
    );
  if (variant === "mobile")
    return (
      <article
        ref={frame}
        className="whatsapp-mobile"
        aria-label={`${session.name}'s WhatsApp`}
      >
        <p
          className="sr-only"
          role="status"
          aria-live="polite"
          aria-atomic="true"
        >
          {announcement}
        </p>
        <div className="phone">
          {showChats ? chatList : conversation}
          <div className="flow-layer" ref={setFlowSurface} />
        </div>
      </article>
    );
  return (
    <article
      ref={frame}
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
        <span className="simulator-open-link">
          <a
            href={userChatHref(session.wa_id, { waba: phone?.waba_id })}
            target="_blank"
            rel="noopener"
          >
            Open in its own window
          </a>
          <CopyButton
            value={
              (typeof window === "undefined" ? "" : window.location.origin) +
              userChatHref(session.wa_id, { waba: phone?.waba_id })
            }
            aria-label={`Copy chat link for ${session.name}`}
            label="Copy link"
          />
        </span>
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
          disabled={!ready}
          aria-busy={pending || undefined}
          aria-label={`${session.online ? "Go offline" : "Go online"} as ${session.name}`}
          onClick={() =>
            void action(`/_palomar/sessions/${session.wa_id}`, "PATCH", {
              online: !session.online,
            })
          }
        >
          {session.online ? "Go offline" : "Go online"}
        </Button>
        {markRead}
      </div>
      <label className="conversation-choice">
        Business number
        <LongSelect
          aria-label={`Business number for ${session.name}`}
          disabled={pending || !connected}
          value={phone?.id ?? ""}
          onChange={choosePhone}
          placeholder="Choose a business number"
          options={Object.values(state.data.phone_numbers).map((phone) => ({
            value: phone.id,
            label: `${state.data.wabas[phone.waba_id]?.name ?? phone.verified_name} · ${phone.waba_id.slice(-4)}`,
            detail: phone.display_phone_number,
          }))}
        />
      </label>
      <div className="phone">
        {showChats ? chatList : conversation}
        <div className="flow-layer" ref={setFlowSurface} />
      </div>
      <div className="simulator-message-tools">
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
