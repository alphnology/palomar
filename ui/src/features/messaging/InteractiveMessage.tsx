import { Button } from "../../components/ui/Primitives";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Message } from "../../protocol";
import type { Choice } from "../../lib/protocol/interactive";
import { isDelivered } from "../../lib/protocol/messages";
import { Form } from "../../components/ui/Form";
import { ActionIcon, HeaderMediaView, webLink } from "./ChatCards";
import { WhatsAppText } from "./WhatsAppText";

export function InteractiveMessage({
  message,
  disabled,
  reply,
  token,
  call,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
  /** Loads uploaded header media; without it, headers show a placeholder. */
  token?: string;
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
      {content.header &&
        (content.header.type === "text" ? (
          <strong className="wa-header-text">{content.header.text}</strong>
        ) : (
          <HeaderMediaView
            kind={content.header.type}
            media={
              content.header.type === "image"
                ? content.header.image
                : content.header.type === "video"
                  ? content.header.video
                  : content.header.document
            }
            token={token ?? ""}
            checked={message.status !== "accepted"}
          />
        ))}
      {content.body && <WhatsAppText text={content.body.text} />}
      {"buttons" in action ? null : "button" in action ? ( // Reply buttons sit under the bubble: see PartsBelow.
        <ListChoice
          button={action.button}
          sections={action.sections}
          disabled={disabled}
          choose={choose}
        />
      ) : "cards" in action ? null : "product_retailer_id" in action ? ( // Carousel cards sit under the bubble: see PartsBelow.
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
        <span className="wa-action">
          <ActionIcon kind="list" />
          View catalog
        </span>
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
        <ContactInfoRequest
          number={message.wa_id}
          disabled={disabled}
          share={() =>
            reply({
              type: "share_contact_info",
              context: { message_id: message.id },
            })
          }
        />
      ) : action.name === "call_permission_request" ? (
        <PermissionPrompt message={message} disabled={disabled} reply={reply} />
      ) : action.name === "cta_url" ? (
        // A CTA URL tap opens the browser; Meta documents no webhook for it.
        webLink(action.parameters.url) ? (
          <a
            className="interactive-link wa-action"
            href={webLink(action.parameters.url) ?? undefined}
            target="_blank"
            rel="noreferrer noopener"
          >
            <ActionIcon kind="link" />
            {action.parameters.display_text}
          </a>
        ) : (
          <span>{action.parameters.display_text}</span>
        )
      ) : (
        <LocationRequest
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
      {content.footer && (
        <small className="wa-footer">{content.footer.text}</small>
      )}
    </div>
  );
}

type ListSection = { title?: string | null; rows: Choice[] };

/**
 * A list message: WhatsApp shows its button under the text and opens the rows in
 * a dialog, each with a radio, and a send button once one is picked.
 */
function ListChoice({
  button,
  sections,
  disabled,
  choose,
}: {
  button: string;
  sections: ListSection[];
  disabled: boolean;
  choose: (choice: Choice) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="wa-action"
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M3 5h2v2H3V5Zm4 0h14v2H7V5ZM3 11h2v2H3v-2Zm4 0h14v2H7v-2Zm-4 6h2v2H3v-2Zm4 0h14v2H7v-2Z" />
        </svg>
        {button}
      </button>
      {/* Outside the bubble, so the bubble's button styles stay off it. */}
      {open &&
        createPortal(
          <ListDialog
            title={button}
            sections={sections}
            close={() => setOpen(false)}
            send={(choice) => {
              setOpen(false);
              choose(choice);
            }}
          />,
          document.body,
        )}
    </>
  );
}

/** WhatsApp's modal sheet: a close button and title over its content. */
function ModalSheet({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      className="wa-list-dialog"
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        // A click on the backdrop lands on the dialog itself.
        if (event.target === event.currentTarget) close();
      }}
    >
      <header>
        <button
          type="button"
          className="wa-list-close"
          aria-label={`Close ${title}`}
          onClick={close}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M19 6.4 17.6 5 12 10.6 6.4 5 5 6.4 10.6 12 5 17.6 6.4 19l5.6-5.6 5.6 5.6 1.4-1.4-5.6-5.6L19 6.4Z" />
          </svg>
        </button>
        <h2>{title}</h2>
      </header>
      {children}
    </dialog>
  );
}

function ListDialog({
  title,
  sections,
  close,
  send,
}: {
  title: string;
  sections: ListSection[];
  close: () => void;
  send: (choice: Choice) => void;
}) {
  const [picked, setPicked] = useState<Choice | null>(null);
  return (
    <ModalSheet title={title} close={close}>
      <div className="wa-list-rows">
        {sections.map((section, index) => (
          <fieldset key={index}>
            {section.title && <legend>{section.title}</legend>}
            {section.rows.map((row) => (
              <label key={row.id}>
                <span>
                  <span>{row.title}</span>
                  {row.description && <small>{row.description}</small>}
                </span>
                <input
                  type="radio"
                  name="list-choice"
                  checked={picked?.id === row.id}
                  onChange={() => setPicked(row)}
                />
              </label>
            ))}
          </fieldset>
        ))}
      </div>
      {picked && (
        <button
          type="button"
          className="wa-list-send"
          aria-label={`Send ${picked.title}`}
          onClick={() => send(picked)}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M3.4 20.4 21 12 3.4 3.6 3.4 10.1 15 12 3.4 13.9Z" />
          </svg>
        </button>
      )}
    </ModalSheet>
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
        className="interactive-call wa-action"
        disabled={disabled || !call || !isDelivered(message.status)}
        onClick={() => void call?.(message.id)}
      >
        <ActionIcon kind="call" />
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

/**
 * A contact-info request. WhatsApp fixes the button's label; tapping it asks which
 * details to send (phone number, username or both) before anything is shared, and
 * closing that sheet sends nothing. Simulated users have no username, so only the
 * number can be picked.
 */
function ContactInfoRequest({
  number,
  disabled,
  share,
}: {
  number: string;
  disabled: boolean;
  share: () => Promise<unknown>;
}) {
  const [open, setOpen] = useState(false);
  const [phone, setPhone] = useState(true);
  return (
    <>
      <button
        type="button"
        className="wa-action"
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={() => {
          setPhone(true);
          setOpen(true);
        }}
      >
        <ActionIcon kind="contact" />
        Send contact info
      </button>
      {open &&
        createPortal(
          <ModalSheet title="Send contact info" close={() => setOpen(false)}>
            <div className="wa-list-rows wa-contact-info">
              <fieldset>
                <legend>Choose what to send</legend>
                <label>
                  <span>
                    <span>Phone number</span>
                    <small>{formatNumber(number)}</small>
                  </span>
                  <input
                    type="checkbox"
                    checked={phone}
                    onChange={(event) => setPhone(event.target.checked)}
                  />
                </label>
                <label className="wa-contact-info-off">
                  <span>
                    <span>Username</span>
                    <small>This simulated user has no username</small>
                  </span>
                  <input type="checkbox" checked={false} disabled />
                </label>
              </fieldset>
            </div>
            {phone && (
              <button
                type="button"
                className="wa-list-send"
                aria-label="Send contact info"
                disabled={disabled}
                onClick={() => {
                  void share();
                  setOpen(false);
                }}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M3.4 20.4 21 12 3.4 3.6 3.4 10.1 15 12 3.4 13.9Z" />
                </svg>
              </button>
            )}
          </ModalSheet>,
          document.body,
        )}
    </>
  );
}

/** A wa_id shown the way WhatsApp writes a number: with its plus sign. */
export function formatNumber(waId: string) {
  return `+${waId}`;
}

/**
 * A location request: WhatsApp shows a "Send location" row; tapping it opens a picker,
 * here a small form for the coordinates.
 */
function LocationRequest({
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
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="wa-action"
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <ActionIcon kind="location" />
        Send location
      </button>
      {open &&
        createPortal(
          <ModalSheet title="Send location" close={() => setOpen(false)}>
            <ShareLocation
              disabled={disabled}
              share={async (location) => {
                await share(location);
                setOpen(false);
              }}
            />
          </ModalSheet>,
          document.body,
        )}
    </>
  );
}

type SharedLocation = {
  latitude: number;
  longitude: number;
  name?: string;
  address?: string;
};

/**
 * WhatsApp's location picker: a map of where the phone is, "Send your current
 * location" (a plain pin, no name or address), or a named place. Live location is
 * left out: the Cloud API does not deliver it. The simulated phone's position is
 * typed in, since the simulator has no GPS.
 */
function ShareLocation({
  disabled,
  share,
}: {
  disabled: boolean;
  share: (location: SharedLocation) => Promise<unknown>;
}) {
  // The phone starts at the position of Meta's location webhook sample.
  const [latitude, setLatitude] = useState("40.78291");
  const [longitude, setLongitude] = useState("-73.95908");
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const lat = Number(latitude);
  const lon = Number(longitude);
  const valid =
    latitude.trim() !== "" &&
    longitude.trim() !== "" &&
    Number.isFinite(lat) &&
    Number.isFinite(lon) &&
    Math.abs(lat) <= 90 &&
    Math.abs(lon) <= 180;
  return (
    <div className="wa-location-picker">
      <MapPreview />
      <fieldset className="wa-location-position">
        <legend>Your phone's position</legend>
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
      </fieldset>
      <button
        type="button"
        className="wa-location-row"
        disabled={disabled || !valid}
        onClick={() => void share({ latitude: lat, longitude: lon })}
      >
        <span className="wa-location-icon" aria-hidden="true">
          <ActionIcon kind="location" />
        </span>
        <span>
          Send your current location
          <small>
            {valid ? `${lat}, ${lon}` : "Enter the phone's position first"}
          </small>
        </span>
      </button>
      <Form
        className="wa-location-place"
        onSubmit={(event) => {
          event.preventDefault();
          if (!valid || !name.trim()) return;
          void share({
            latitude: lat,
            longitude: lon,
            name: name.trim(),
            ...(address.trim() ? { address: address.trim() } : {}),
          });
        }}
      >
        <h3>Or send a place</h3>
        <label>
          Your place name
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
        <button
          type="submit"
          className="wa-location-send"
          disabled={disabled || !valid || !name.trim()}
        >
          Send this place
        </button>
      </Form>
    </div>
  );
}

/** A drawn street map with a pin: the simulator loads no map tiles. */
export function MapPreview() {
  return (
    <svg
      className="wa-map"
      viewBox="0 0 240 120"
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      <rect width="240" height="120" className="wa-map-land" />
      <path
        className="wa-map-road"
        d="M-10 34 L250 18 M-10 86 L250 98 M60 -10 L44 130 M150 -10 L170 130 M210 -10 L196 130"
      />
      <path className="wa-map-minor" d="M-10 60 L250 58 M104 -10 L110 130" />
      <path
        className="wa-map-pin"
        d="M120 30a14 14 0 0 0-14 14c0 10.5 14 26 14 26s14-15.5 14-26a14 14 0 0 0-14-14Zm0 19a5 5 0 1 1 0-10 5 5 0 0 1 0 10Z"
      />
    </svg>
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
