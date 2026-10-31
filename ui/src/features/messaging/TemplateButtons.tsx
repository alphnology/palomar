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
  const received = ["delivered", "read"].includes(message.status);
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
