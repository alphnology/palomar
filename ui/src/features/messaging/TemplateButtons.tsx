import { isDelivered } from "../../lib/protocol/messages";
import { CopyButton } from "../../components/ui/Primitives";
import type { Message } from "../../protocol";
import { CallButton, PermissionPrompt } from "./InteractiveMessage";

// Business-supplied URLs open only as plain web links, never as script URLs.
function webLink(url: string): string | null {
  try {
    const parsed = new URL(url);
    return ["http:", "https:"].includes(parsed.protocol) ? parsed.href : null;
  } catch {
    return null;
  }
}

export function TemplateButtons({
  message,
  disabled,
  reply,
  call,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
  call?: (messageId: string) => Promise<unknown>;
}) {
  // Meta reports quick-reply taps only for a template message the user has received.
  const received = isDelivered(message.status);
  if (message.template?.call_permission_request)
    return (
      <PermissionPrompt
        message={message}
        disabled={disabled || !received}
        reply={reply}
      />
    );
  // The Flow button is drawn with its Flow; see FlowMessage.
  const buttons = (message.template?.buttons ?? []).filter(
    (button) => button.type !== "flow",
  );
  if (!buttons.length) return null;
  // Meta: once a limited-time offer expires, its copy code button no longer appears.
  const offer = message.template?.limited_time_offer;
  const offerExpired =
    offer !== undefined && offer.expiration_time_ms < Date.now();
  return (
    <div className="template-buttons">
      {buttons.map((button, index) => {
        if (button.type === "voice_call")
          return (
            <CallButton
              key={index}
              message={message}
              label={button.text}
              ttlMinutes={button.ttl_minutes}
              disabled={disabled}
              call={call}
            />
          );
        if (button.type === "request_contact_info")
          return (
            <button
              key={index}
              type="button"
              disabled={disabled || !received}
              onClick={() =>
                void reply({
                  type: "share_contact_info",
                  context: { message_id: message.id },
                })
              }
            >
              Share phone number
            </button>
          );
        if (button.type === "quick_reply")
          return (
            <button
              key={index}
              type="button"
              disabled={disabled || !received}
              onClick={() =>
                void reply({
                  type: "button",
                  context: { message_id: message.id },
                  button: { payload: button.payload, text: button.text },
                })
              }
            >
              {button.text}
            </button>
          );
        if (button.type === "url") {
          const href = webLink(button.url);
          return href ? (
            <a
              key={index}
              href={href}
              target="_blank"
              rel="noreferrer noopener"
            >
              {button.text}
            </a>
          ) : (
            <span key={index}>{button.text}</span>
          );
        }
        if (button.type === "phone_number")
          return (
            <span key={index} title={button.phone_number}>
              {button.text} · {button.phone_number}
            </span>
          );
        if (button.type === "otp")
          return (
            <CopyButton
              key={index}
              value={button.code}
              label={button.text}
              aria-label={`${button.text} ${button.code}`}
            />
          );
        if (button.type === "copy_code")
          return offerExpired ? null : (
            <CopyButton
              key={index}
              value={button.code}
              label={`Copy offer code ${button.code}`}
            />
          );
        return null;
      })}
    </div>
  );
}

// A linked header is never fetched: the simulator names it and offers the link.
// Location headers show their place, like a location message.
export function HeaderLink({ message }: { message: Message }) {
  const header = message.template?.header_attachment;
  if (header?.type === "location") {
    const { latitude, longitude, name, address } = header.location;
    return (
      <div className="template-header-attachment">
        <strong>{name ?? "Location"}</strong>
        {address && <small>{address}</small>}
        <small>
          {latitude}, {longitude}
        </small>
      </div>
    );
  }
  if (header?.type !== "link") return null;
  const href = webLink(header.link);
  return (
    <div className="template-header-attachment">
      <strong>
        {header.kind} header{header.filename ? ` · ${header.filename}` : ""}
      </strong>
      <small>Sent by link; the simulator does not load it.</small>
      {href ? (
        <a href={href} target="_blank" rel="noreferrer noopener">
          {header.link}
        </a>
      ) : (
        <small>{header.link}</small>
      )}
    </div>
  );
}

// A limited-time offer's heading and, when the template shows it, its expiration.
export function OfferDetails({ message }: { message: Message }) {
  const offer = message.template?.limited_time_offer;
  if (!offer) return null;
  return (
    <div className="template-offer">
      <strong>{offer.text}</strong>
      {offer.has_expiration && (
        <small>
          Offer ends {new Date(offer.expiration_time_ms).toLocaleString()}
        </small>
      )}
    </div>
  );
}

// A tap target turns the message into a link with a custom title.
export function TapTargets({ message }: { message: Message }) {
  const targets = message.template?.tap_target_configuration ?? [];
  if (!targets.length) return null;
  return (
    <div className="template-tap-targets">
      {targets.map((target, index) => {
        const href = webLink(target.url);
        return href ? (
          <a key={index} href={href} target="_blank" rel="noreferrer noopener">
            {target.title}
          </a>
        ) : (
          <span key={index}>{target.title}</span>
        );
      })}
    </div>
  );
}
