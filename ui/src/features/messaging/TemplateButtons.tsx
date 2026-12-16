import { isDelivered } from "../../lib/protocol/messages";
import { CopyButton } from "../../components/ui/Primitives";
import type { Message } from "../../protocol";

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
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
}) {
  const buttons = message.template?.buttons ?? [];
  if (!buttons.length) return null;
  // Meta reports quick-reply taps only for a template message the user has received.
  const received = isDelivered(message.status);
  return (
    <div className="template-buttons">
      {buttons.map((button, index) => {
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
        return (
          <CopyButton
            key={index}
            value={button.code}
            label={`Copy offer code ${button.code}`}
          />
        );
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
