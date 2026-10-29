import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Message } from "../../protocol";
import type { Choice } from "../../lib/protocol/interactive";

export function InteractiveMessage({
  message,
  disabled,
  reply,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
}) {
  if (message.rich?.type !== "interactive") return null;
  const content = message.rich.data;
  const choose = (choice: Choice) =>
    void reply({
      type: "interactive",
      context: { message_id: message.id },
      interactive:
        content.type === "button"
          ? { type: "button_reply", button_reply: choice }
          : { type: "list_reply", list_reply: choice },
    });
  return (
    <div className="interactive-message">
      {content.header && <strong>{content.header.text}</strong>}
      <p>{content.body.text}</p>
      {"buttons" in content.action ? (
        content.action.buttons.map((button) => (
          <button
            key={button.reply.id}
            disabled={disabled}
            onClick={() => choose(button.reply)}
          >
            {button.reply.title}
          </button>
        ))
      ) : (
        <details>
          <summary>{content.action.button}</summary>
          {content.action.sections.map((section, index) => (
            <div key={index}>
              {section.title && <strong>{section.title}</strong>}
              {section.rows.map((row) => (
                <button
                  key={row.id}
                  disabled={disabled}
                  onClick={() => choose(row)}
                >
                  {row.title}
                  {row.description && <small>{row.description}</small>}
                </button>
              ))}
            </div>
          ))}
        </details>
      )}
      {content.footer && <small>{content.footer.text}</small>}
    </div>
  );
}

export function InteractiveComposer({
  disabled,
  send,
}: {
  disabled: boolean;
  send: (body: object) => Promise<unknown>;
}) {
  const [kind, setKind] = useState("button");
  const [body, setBody] = useState("");
  const [options, setOptions] = useState("Yes\nNo");
  const titles = options
    .split("\n")
    .map((value) => value.trim())
    .filter(Boolean);
  const valid =
    titles.length > 0 &&
    titles.length <= (kind === "button" ? 3 : 10) &&
    titles.every(
      (title) => Array.from(title).length <= (kind === "button" ? 20 : 24),
    );
  return (
    <details className="quick-send disclosure">
      <summary>Send reply buttons or a list</summary>
      <p className="muted">
        One choice per line. IDs are option_1, option_2, and so on; the bot
        receives the ID and title selected in the simulator.
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!valid) return;
          const choices = titles.map((title, index) => ({
            id: `option_${index + 1}`,
            title,
          }));
          void send({
            type: "interactive",
            interactive: {
              type: kind,
              body: { text: body },
              action:
                kind === "button"
                  ? {
                      buttons: choices.map((reply) => ({
                        type: "reply",
                        reply,
                      })),
                    }
                  : {
                      button: "Choose an option",
                      sections: [{ rows: choices }],
                    },
            },
          });
        }}
      >
        <label>
          Interactive message type
          <select
            value={kind}
            onChange={(event) => setKind(event.target.value)}
            disabled={disabled}
          >
            <option value="button">Reply buttons</option>
            <option value="list">List</option>
          </select>
        </label>
        <label>
          Interactive body
          <textarea
            required
            maxLength={1024}
            value={body}
            onChange={(event) => setBody(event.target.value)}
            disabled={disabled}
          />
        </label>
        <label>
          Choice titles
          <textarea
            required
            maxLength={300}
            value={options}
            onChange={(event) => setOptions(event.target.value)}
            disabled={disabled}
          />
        </label>
        {!valid && (
          <p className="notice">
            Use 1–3 titles of up to 20 characters for buttons, or 1–10 titles of
            up to 24 characters for lists.
          </p>
        )}
        <Button disabled={disabled || !valid}>Send interactive message</Button>
      </form>
    </details>
  );
}
