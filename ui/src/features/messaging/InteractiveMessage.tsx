import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Message } from "../../protocol";
import type {
  CarouselCard,
  Choice,
  InteractiveHeader,
} from "../../lib/protocol/interactive";
import { Form } from "../../components/ui/Form";
import { isDelivered } from "../../lib/protocol/messages";

export function InteractiveMessage({
  message,
  disabled,
  reply,
  call,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
  // The user taps a call button: Palomar starts a call carrying its payload.
  call?: (messageId: string) => Promise<unknown>;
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
  const action = content.action;
  return (
    <div className="interactive-message">
      {content.header && <InteractiveHeaderView header={content.header} />}
      {content.body && <p>{content.body.text}</p>}
      {"buttons" in action ? (
        action.buttons.map((button) => (
          <button
            key={button.reply.id}
            disabled={disabled}
            onClick={() => choose(button.reply)}
          >
            {button.reply.title}
          </button>
        ))
      ) : "button" in action ? (
        <details>
          <summary>{action.button}</summary>
          {action.sections.map((section, index) => (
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
      ) : "cards" in action ? (
        <Carousel cards={action.cards} />
      ) : "product_retailer_id" in action ? (
        // Palomar keeps no inventory, so products are named by their retailer ID.
        <div className="interactive-card">
          <strong>Product {action.product_retailer_id}</strong>
          <small>Catalog {action.catalog_id}</small>
        </div>
      ) : "sections" in action ? (
        <details>
          <summary>View items</summary>
          {action.sections.map((section, index) => (
            <div key={index}>
              {section.title && <strong>{section.title}</strong>}
              {section.product_items.map((item) => (
                <p key={item.product_retailer_id}>
                  Product {item.product_retailer_id}
                </p>
              ))}
            </div>
          ))}
        </details>
      ) : action.name === "catalog_message" ? (
        <span className="interactive-call">View catalog</span>
      ) : action.name === "voice_call" ? (
        // WhatsApp's default label is "Call Now" and the button lasts 7 days.
        <CallButton
          message={message}
          label={action.parameters?.display_text ?? "Call Now"}
          ttlMinutes={action.parameters?.ttl_minutes ?? 10080}
          disabled={disabled}
          call={call}
        />
      ) : action.name === "address_message" ? (
        <AddressRequest parameters={action.parameters} />
      ) : action.name === "request_contact_info" ? (
        // Meta's fixed button: the tap shares the user's own number.
        <button
          disabled={disabled}
          onClick={() =>
            void reply({
              type: "share_contact_info",
              context: { message_id: message.id },
            })
          }
        >
          Share phone number
        </button>
      ) : action.name === "call_permission_request" ? (
        <PermissionPrompt message={message} disabled={disabled} reply={reply} />
      ) : action.name === "cta_url" ? (
        // A CTA URL tap opens the browser; Meta documents no webhook for it.
        webLink(action.parameters.url) ? (
          <a
            className="interactive-link"
            href={webLink(action.parameters.url) ?? undefined}
            target="_blank"
            rel="noreferrer noopener"
          >
            {action.parameters.display_text}
          </a>
        ) : (
          <span>{action.parameters.display_text}</span>
        )
      ) : (
        <ShareLocation
          disabled={disabled}
          share={(location) =>
            reply({
              type: "location",
              context: { message_id: message.id },
              location,
            })
          }
        />
      )}
      {content.footer && <small>{content.footer.text}</small>}
    </div>
  );
}

// WhatsApp's permission prompt: allow for 7 days, always, or decline.
export function PermissionPrompt({
  message,
  disabled,
  reply,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
}) {
  return (
    <div>
      {PERMISSION_CHOICES.map(({ label, reply: answer }) => (
        <button
          key={label}
          disabled={disabled}
          onClick={() =>
            void reply({
              type: "interactive",
              context: { message_id: message.id },
              interactive: {
                type: "call_permission_reply",
                call_permission_reply: answer,
              },
            })
          }
        >
          {label}
        </button>
      ))}
    </div>
  );
}

// A call button lasts ttl_minutes from the send; Palomar refuses a tap after that.
export function CallButton({
  message,
  label,
  ttlMinutes,
  disabled,
  call,
}: {
  message: Message;
  label: string;
  ttlMinutes: number;
  disabled: boolean;
  call?: (messageId: string) => Promise<unknown>;
}) {
  const expires = new Date(
    (Number(message.timestamp) + ttlMinutes * 60) * 1000,
  );
  return (
    <div>
      <button
        className="interactive-call"
        disabled={disabled || !call || !isDelivered(message.status)}
        onClick={() => void call?.(message.id)}
      >
        {label}
      </button>
      <small>WhatsApp call button · expires {expires.toLocaleString()}</small>
    </div>
  );
}

const PERMISSION_CHOICES = [
  {
    label: "Allow for 7 days",
    reply: { response: "accept", is_permanent: false },
  },
  { label: "Always allow", reply: { response: "accept", is_permanent: true } },
  { label: "Don't allow", reply: { response: "reject" } },
] as const;

// Card media is named, not loaded; quick-reply taps on a card have no documented webhook.
function Carousel({ cards }: { cards: CarouselCard[] }) {
  return (
    <div className="interactive-carousel">
      {[...cards]
        .sort((left, right) => left.card_index - right.card_index)
        .map((card) => (
          <div key={card.card_index} className="interactive-card">
            {card.type === "product" ? (
              <>
                <strong>Product {card.action.product_retailer_id}</strong>
                <small>Catalog {card.action.catalog_id}</small>
              </>
            ) : (
              <>
                <InteractiveHeaderView header={card.header} />
                {card.body && <p>{card.body.text}</p>}
                {"buttons" in card.action ? (
                  card.action.buttons.map((button) => (
                    <span
                      key={button.quick_reply.id}
                      className="interactive-call"
                    >
                      {button.quick_reply.title}
                    </span>
                  ))
                ) : webLink(card.action.parameters.url) ? (
                  <a
                    className="interactive-link"
                    href={webLink(card.action.parameters.url) ?? undefined}
                    target="_blank"
                    rel="noreferrer noopener"
                  >
                    {card.action.parameters.display_text}
                  </a>
                ) : (
                  <span>{card.action.parameters.display_text}</span>
                )}
              </>
            )}
          </div>
        ))}
    </div>
  );
}

// The address form is shown read-only: what the business prefilled or flagged.
function AddressRequest({
  parameters,
}: {
  parameters: {
    country: string;
    values?: Record<string, string>;
    saved_addresses?: { id: string; value: Record<string, string> }[];
    validation_errors?: Record<string, string>;
  };
}) {
  return (
    <details>
      <summary>Address form ({parameters.country})</summary>
      {Object.entries(parameters.values ?? {}).map(([field, value]) => (
        <p key={field}>
          {field}: {value}
          {parameters.validation_errors?.[field] && (
            <small> · {parameters.validation_errors[field]}</small>
          )}
        </p>
      ))}
      {parameters.saved_addresses?.map((saved) => (
        <p key={saved.id}>
          Saved {saved.id}:{" "}
          {Object.values(saved.value).filter(Boolean).join(", ")}
        </p>
      ))}
    </details>
  );
}

// Business-supplied URLs open only as plain web links, never as script URLs.
function webLink(url: string): string | null {
  try {
    const parsed = new URL(url);
    return ["http:", "https:"].includes(parsed.protocol) ? parsed.href : null;
  } catch {
    return null;
  }
}

// Media headers are named, not loaded: links are never fetched by the simulator.
function InteractiveHeaderView({ header }: { header: InteractiveHeader }) {
  if (header.type === "text") return <strong>{header.text}</strong>;
  const media =
    header.type === "image"
      ? header.image
      : header.type === "video"
        ? header.video
        : header.document;
  return (
    <div className="template-header-attachment">
      <strong>{header.type} header</strong>
      <small>
        {media.id
          ? `Uploaded media ${media.id}`
          : `Sent by link; the simulator does not load it: ${media.link ?? ""}`}
      </small>
    </div>
  );
}

// Answers a location request with a location message that quotes the request.
function ShareLocation({
  disabled,
  share,
}: {
  disabled: boolean;
  share: (location: {
    latitude: number;
    longitude: number;
    name?: string;
    address?: string;
  }) => Promise<unknown>;
}) {
  const [latitude, setLatitude] = useState("");
  const [longitude, setLongitude] = useState("");
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const lat = Number(latitude);
  const lon = Number(longitude);
  const valid =
    latitude.trim() !== "" &&
    longitude.trim() !== "" &&
    Math.abs(lat) <= 90 &&
    Math.abs(lon) <= 180;
  return (
    <Form
      className="share-location"
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid) return;
        void share({
          latitude: lat,
          longitude: lon,
          ...(name ? { name } : {}),
          ...(address ? { address } : {}),
        });
      }}
    >
      <label>
        Your latitude
        <input
          inputMode="decimal"
          value={latitude}
          disabled={disabled}
          onChange={(event) => setLatitude(event.target.value)}
        />
      </label>
      <label>
        Your longitude
        <input
          inputMode="decimal"
          value={longitude}
          disabled={disabled}
          onChange={(event) => setLongitude(event.target.value)}
        />
      </label>
      <label>
        Your place name (optional)
        <input
          maxLength={256}
          value={name}
          disabled={disabled}
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <label>
        Your address (optional)
        <input
          maxLength={256}
          value={address}
          disabled={disabled}
          onChange={(event) => setAddress(event.target.value)}
        />
      </label>
      <button type="submit" disabled={disabled || !valid}>
        Send location
      </button>
    </Form>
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
  const [displayText, setDisplayText] = useState("");
  const [url, setUrl] = useState("https://");
  const choicesKind = kind === "button" || kind === "list";
  const titles = options
    .split("\n")
    .map((value) => value.trim())
    .filter(Boolean);
  const valid =
    kind === "location_request_message" ||
    (kind === "cta_url" &&
      Array.from(displayText.trim()).length >= 1 &&
      Array.from(displayText).length <= 20 &&
      webLink(url) !== null) ||
    (choicesKind &&
      titles.length > 0 &&
      titles.length <= (kind === "button" ? 3 : 10) &&
      titles.every(
        (title) => Array.from(title).length <= (kind === "button" ? 20 : 24),
      ));
  return (
    <details className="quick-send disclosure">
      <summary>Send an interactive message</summary>
      <p className="muted">
        One choice per line. IDs are option_1, option_2, and so on; the bot
        receives the ID and title selected in the simulator.
      </p>
      <Form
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
                kind === "cta_url"
                  ? {
                      name: "cta_url",
                      parameters: { display_text: displayText, url },
                    }
                  : kind === "location_request_message"
                    ? { name: "send_location" }
                    : kind === "button"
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
            <option value="cta_url">Call-to-action URL button</option>
            <option value="location_request_message">Location request</option>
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
        {choicesKind && (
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
        )}
        {kind === "cta_url" && (
          <>
            <label>
              Button text
              <input
                required
                maxLength={20}
                value={displayText}
                onChange={(event) => setDisplayText(event.target.value)}
                disabled={disabled}
              />
            </label>
            <label>
              Button URL
              <input
                required
                inputMode="url"
                maxLength={2048}
                value={url}
                onChange={(event) => setUrl(event.target.value)}
                disabled={disabled}
              />
            </label>
          </>
        )}
        {!valid && choicesKind && (
          <p className="notice">
            Use 1–3 titles of up to 20 characters for buttons, or 1–10 titles of
            up to 24 characters for lists.
          </p>
        )}
        {!valid && kind === "cta_url" && (
          <p className="notice">
            Use button text of up to 20 characters and an http(s) URL.
          </p>
        )}
        <Button disabled={disabled || !valid}>Send interactive message</Button>
      </Form>
    </details>
  );
}
