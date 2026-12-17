import { isDelivered } from "../../lib/protocol/messages";
import { CopyButton } from "../../components/ui/Primitives";
import type { HeaderAttachment, Message, RenderedButton } from "../../protocol";
import { CallButton, PermissionPrompt } from "./InteractiveMessage";
import { BookingDetails } from "./BookingDetails";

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
      {buttons.map((button, index) => (
        <TemplateButton
          key={index}
          message={message}
          button={button}
          disabled={disabled}
          reply={reply}
          call={call}
          offerExpired={offerExpired}
        />
      ))}
    </div>
  );
}

function TemplateButton({
  message,
  button,
  disabled,
  reply,
  call,
  offerExpired = false,
}: {
  message: Message;
  button: RenderedButton;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
  call?: (messageId: string) => Promise<unknown>;
  offerExpired?: boolean;
}) {
  const received = isDelivered(message.status);
  switch (button.type) {
    case "booking_status":
      return (
        <BookingDetails
          booking={button.booking}
          disabled={disabled || !received}
        />
      );
    case "voice_call":
      return (
        <CallButton
          message={message}
          label={button.text}
          ttlMinutes={button.ttl_minutes}
          disabled={disabled}
          call={call}
        />
      );
    case "request_contact_info":
      return (
        <button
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
    case "quick_reply":
      return (
        <button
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
    case "url": {
      const href = webLink(button.url);
      return href ? (
        <a href={href} target="_blank" rel="noreferrer noopener">
          {button.text}
        </a>
      ) : (
        <span>{button.text}</span>
      );
    }
    case "phone_number":
      return (
        <span title={button.phone_number}>
          {button.text} · {button.phone_number}
        </span>
      );
    case "otp":
      return (
        <CopyButton
          value={button.code}
          label={button.text}
          aria-label={`${button.text} ${button.code}`}
        />
      );
    case "copy_code":
      return offerExpired ? null : (
        <CopyButton
          value={button.code}
          label={`Copy offer code ${button.code}`}
        />
      );
    // Palomar keeps no inventory, so products are named by their retailer ID and
    // catalog taps open nothing; Meta's order webhooks are not simulated.
    case "catalog":
      return (
        <span className="interactive-call">
          {button.text}
          {button.thumbnail_product_retailer_id &&
            ` · thumbnail ${button.thumbnail_product_retailer_id}`}
        </span>
      );
    case "spm":
      return <span className="interactive-call">{button.text}</span>;
    case "mpm":
      return (
        <details>
          <summary>{button.text}</summary>
          {button.sections.map((section, index) => (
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
      );
    default:
      return null;
  }
}

// Media and product cards side by side; a card's quick reply reports a button reply.
export function TemplateCarousel({
  message,
  disabled,
  reply,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<unknown>;
}) {
  const cards = message.template?.carousel ?? [];
  if (!cards.length) return null;
  return (
    <div className="interactive-carousel template-carousel">
      {cards.map((card) => (
        <div key={card.card_index} className="interactive-card">
          <AttachmentView header={card.header} />
          {card.body && <p>{card.body}</p>}
          {(card.buttons ?? []).map((button, index) => (
            <TemplateButton
              key={index}
              message={message}
              button={button}
              disabled={disabled}
              reply={reply}
            />
          ))}
        </div>
      ))}
    </div>
  );
}

// A linked header is never fetched: the simulator names it and offers the link.
// Location headers show their place, like a location message.
export function HeaderLink({ message }: { message: Message }) {
  const header = message.template?.header_attachment;
  // Uploaded media headers are drawn as media attachments.
  if (!header || header.type === "media") return null;
  return <AttachmentView header={header} />;
}

function AttachmentView({ header }: { header: HeaderAttachment }) {
  if (header.type === "location") {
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
  if (header.type === "product")
    return (
      <div className="template-header-attachment">
        <strong>Product {header.product.product_retailer_id}</strong>
        <small>Catalog {header.product.catalog_id}</small>
      </div>
    );
  if (header.type === "media")
    return (
      <div className="template-header-attachment">
        <strong>
          {header.media.kind} header · {header.media.filename}
        </strong>
      </div>
    );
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
