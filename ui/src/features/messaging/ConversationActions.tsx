import { isDelivered } from "../../lib/protocol/messages";
import { Button, Choices, ResultNotice } from "../../components/ui/Primitives";
import { resultId } from "../../lib/api/messages";
import { useCredential } from "../../state/credentials";
import { useState } from "react";
import { webLink } from "./ChatCards";
import type { Message, Snapshot } from "../../protocol";
import { controlRequest } from "../../lib/api/client";

const REACTION_TARGET_LIMIT = 50;
export const reactionChoices = ["👍", "❤️", "😂", "😮", "😢", "🙏"];
export function messagePreview(message: Message): string {
  // Meta's Flow response body is a bare "Sent"; say what was sent.
  if (message.rich?.type === "nfm_reply") return "Flow response sent";
  return message.body || message.media?.filename || "Message";
}
export function quotedMessage(
  message: Message,
  history: ReadonlyMap<string, Message>,
): Message | undefined {
  const parent = message.reply_to ? history.get(message.reply_to) : undefined;
  return parent?.phone_number_id === message.phone_number_id &&
    parent?.wa_id === message.wa_id
    ? parent
    : undefined;
}
export function indexReactions(
  history: Message[],
  phone: string,
  user: string,
): Map<string, Map<Message["direction"], string>> {
  const result = new Map<string, Map<Message["direction"], string>>();
  for (const message of history) {
    if (
      message.phone_number_id !== phone ||
      message.wa_id !== user ||
      message.rich?.type !== "reaction" ||
      !isDelivered(message.status)
    )
      continue;
    const { message_id, emoji } = message.rich.data;
    const reactions =
      result.get(message_id) ?? new Map<Message["direction"], string>();
    if (emoji) reactions.set(message.direction, emoji);
    else reactions.delete(message.direction);
    result.set(message_id, reactions);
  }
  return result;
}
export function ReplyQuote({
  message,
  parent,
  business,
}: {
  message: Message;
  parent: Message | undefined;
  /** The business's display name; WhatsApp names the quoted author. */
  business?: string;
}) {
  if (!message.reply_to) return null;
  const quoted = parent && quotedPart(message, parent);
  return (
    <blockquote className={`reply-quote${quoted?.image ? " with-thumb" : ""}`}>
      <span>
        <small>
          {parent
            ? parent.direction === "outbound"
              ? (business ?? "Business")
              : "You"
            : "Earlier message"}
        </small>
        {quoted?.title && <strong>{quoted.title}</strong>}
        <p>
          {quoted
            ? quoted.text
            : parent
              ? messagePreview(parent)
              : "Original message unavailable"}
        </p>
      </span>
      {quoted?.image && <img src={quoted.image} alt="" />}
    </blockquote>
  );
}

/**
 * What WhatsApp quotes from an interactive message: a tapped carousel card (its first
 * line as the title, the rest, and its picture), or the header above the body.
 */
export function quotedPart(
  message: Message,
  parent: Message,
): { title?: string; text: string; image?: string } | null {
  if (parent.rich?.type !== "interactive") return null;
  const content = parent.rich.data;
  if ("cards" in content.action) {
    const payload =
      message.rich?.type === "button" ? message.rich.data.payload : null;
    const card = content.action.cards.find(
      (card) =>
        card.type === "cta_url" &&
        "buttons" in card.action &&
        card.action.buttons.some((button) => button.quick_reply.id === payload),
    );
    if (card?.type !== "cta_url") return null;
    const [first = "", ...rest] = (card.body?.text ?? "").split("\n");
    const link =
      card.header.type === "image" && parent.status !== "accepted"
        ? card.header.image.link
        : undefined;
    return {
      title: plain(first),
      text: rest.join(" ").trim(),
      image: link && webLink(link) ? webLink(link)! : undefined,
    };
  }
  if (content.header?.type !== "text") return null;
  return { title: content.header.text, text: content.body?.text ?? "" };
}

// A quote shows a title without WhatsApp's formatting marks around it.
function plain(text: string) {
  return text.replace(/^([*_~])(.+)\1$/, "$2");
}
export function MessageActions({
  message,
  reactions,
  disabled,
  onReply,
  onReaction,
}: {
  message: Message;
  reactions: ReadonlyMap<Message["direction"], string>;
  disabled: boolean;
  onReply: () => void;
  onReaction: (emoji: string) => void;
}) {
  const own = reactions.get("inbound") ?? "";
  return (
    <>
      {reactions.size > 0 && (
        <div className="reaction-badges" aria-label="Message reactions">
          {[...reactions].map(([direction, emoji]) => (
            <span
              key={direction}
              aria-label={`${direction === "inbound" ? "User" : "Business"} reaction ${emoji}`}
            >
              {emoji}
              <small>{direction === "inbound" ? "You" : "Business"}</small>
            </span>
          ))}
        </div>
      )}
      <details className="message-actions">
        <summary
          aria-label={`Message actions: ${messagePreview(message).slice(0, 60)}`}
        >
          <span className="sr-only">Message actions</span>
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            aria-hidden="true"
          >
            <path d="m6 9 6 6 6-6" />
          </svg>
        </summary>
        <button
          disabled={disabled}
          onClick={onReply}
          aria-label={`Reply to ${message.direction === "outbound" ? "business" : "user"} message: ${messagePreview(message).slice(0, 60)}`}
        >
          Reply
        </button>
        {/* Buttons, not a select: a select's change event fires on each arrow
            key in some browsers, which would send one reaction per keypress. */}
        <div
          className="reaction-choices"
          role="group"
          aria-label={`Reaction for ${messagePreview(message).slice(0, 60)}`}
        >
          {reactionChoices.map((emoji) => (
            <button
              type="button"
              key={emoji}
              disabled={disabled}
              aria-pressed={own === emoji}
              aria-label={
                own === emoji ? `Remove reaction ${emoji}` : `React ${emoji}`
              }
              onClick={() => onReaction(own === emoji ? "" : emoji)}
            >
              {emoji}
            </button>
          ))}
          {own && !reactionChoices.includes(own) && (
            <button
              type="button"
              disabled={disabled}
              aria-pressed="true"
              aria-label={`Remove reaction ${own}`}
              onClick={() => onReaction("")}
            >
              {own}
            </button>
          )}
        </div>
      </details>
    </>
  );
}

export function ReactionPanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [selected, setSelected] = useState("");
  const [emoji, setEmoji] = useState("👍");
  const [token] = useCredential(state?.data.waba_id);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  // Match the server's rule (delivered, within 30 days) and list only the
  // newest targets so up to 1024 retained messages do not render as cards.
  const cutoff = Date.now() / 1000 - 30 * 24 * 60 * 60;
  const eligible = (state?.data.messages ?? [])
    .filter(
      (message) =>
        isDelivered(message.status) &&
        message.rich?.type !== "reaction" &&
        Number(message.timestamp) >= cutoff,
    )
    .slice(-REACTION_TARGET_LIMIT)
    .reverse();
  const target = eligible.find((message) => message.id === selected);
  return (
    <section className="panel quick-send">
      <h2>React to a message</h2>
      <p className="muted">
        React as the business to a message delivered in the last 30 days. Choose
        “Remove reaction” to take yours back.
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!target) return;
          setBusy(true);
          setIssue(null);
          setNotice(null);
          void controlRequest(
            `/v26.0/${target.phone_number_id}/messages`,
            "POST",
            {
              messaging_product: "whatsapp",
              to: target.wa_id,
              access_token: token,
              type: "reaction",
              reaction: { message_id: target.id, emoji },
            },
          )
            .then((result) =>
              setNotice({
                text: "Reaction accepted. Check delivery status in the webhook journal.",
                id: resultId(result),
              }),
            )
            .catch((error: unknown) =>
              setIssue(
                error instanceof Error ? error.message : "Reaction failed.",
              ),
            )
            .finally(() => setBusy(false));
        }}
      >
        <div className="form-grid">
          <Choices
            label="Reaction target"
            value={target?.id ?? ""}
            onChange={setSelected}
            disabled={busy || !connected}
            empty="No delivered messages from the last 30 days to react to."
            choices={eligible.map((message) => ({
              value: message.id,
              title: messagePreview(message).slice(0, 80) || "(no text)",
              detail: `${message.direction === "inbound" ? "From" : "To"} ${message.wa_id}`,
              meta: new Date(Number(message.timestamp) * 1000).toLocaleString(),
            }))}
          />
          <label>
            Business reaction
            <select
              value={emoji}
              onChange={(event) => setEmoji(event.target.value)}
              disabled={busy || !connected}
            >
              <option value="">Remove reaction</option>
              {reactionChoices.map((emoji) => (
                <option key={emoji}>{emoji}</option>
              ))}
            </select>
          </label>
        </div>
        <div className="form-actions">
          <Button variant="primary" disabled={busy || !connected || !target}>
            Send business reaction
          </Button>
          {!target && connected && (
            <small className="field-hint">
              Choose a delivered message to react to.
            </small>
          )}
        </div>
      </form>
      {issue && (
        <p role="alert" className="notice error">
          {issue}
        </p>
      )}
      {notice && <ResultNotice {...notice} />}
    </section>
  );
}
