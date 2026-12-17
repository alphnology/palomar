import { useEffect, useState } from "react";
import { fetchMediaBlob } from "../../lib/api/media";
import type { Message } from "../../protocol";
import type {
  CarouselCard,
  Choice,
  HeaderMedia,
} from "../../lib/protocol/interactive";
import { WhatsAppText } from "./WhatsAppText";

type Reply = (body: object) => Promise<unknown>;

/** Small icons WhatsApp puts on its action rows. */
export function ActionIcon({
  kind,
}: {
  kind: "reply" | "link" | "list" | "call" | "location" | "contact";
}) {
  const paths = {
    reply: "M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1-5-4-10-11-11Z",
    link: "M14 3v2h3.6l-9.8 9.8 1.4 1.4L19 6.4V10h2V3h-7ZM19 19H5V5h7V3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7h-2v7Z",
    list: "M3 5h2v2H3V5Zm4 0h14v2H7V5ZM3 11h2v2H3v-2Zm4 0h14v2H7v-2Zm-4 6h2v2H3v-2Zm4 0h14v2H7v-2Z",
    call: "M6.6 10.8a15.1 15.1 0 0 0 6.6 6.6l2.2-2.2c.3-.3.7-.4 1-.2 1.1.4 2.3.6 3.6.6.6 0 1 .4 1 1V20c0 .6-.4 1-1 1A17 17 0 0 1 3 4c0-.6.4-1 1-1h3.5c.6 0 1 .4 1 1 0 1.3.2 2.5.6 3.6.1.3 0 .7-.2 1l-2.3 2.2Z",
    location:
      "M12 2a7 7 0 0 0-7 7c0 5.2 7 13 7 13s7-7.8 7-13a7 7 0 0 0-7-7Zm0 9.5a2.5 2.5 0 1 1 0-5 2.5 2.5 0 0 1 0 5Z",
    contact:
      "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm0 2c-2.7 0-8 1.3-8 4v2h16v-2c0-2.7-5.3-4-8-4Z",
  };
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[kind]} />
    </svg>
  );
}

/**
 * A media header: uploaded media loads from Palomar; a linked image shows from its
 * link once Palomar has downloaded and checked it, as linked media messages do.
 */
export function HeaderMediaView({
  kind,
  media,
  token,
  checked,
}: {
  kind: "image" | "video" | "document";
  media: HeaderMedia;
  token: string;
  /** Palomar fetched the message's links: it left `accepted`. */
  checked: boolean;
}) {
  const [image, setImage] = useState<{
    id: string;
    token: string;
    url: string;
  } | null>(null);
  const uploaded = kind === "image" ? media.id : undefined;
  useEffect(() => {
    if (!uploaded || !token) return;
    const controller = new AbortController();
    let objectUrl: string | undefined;
    let live = true;
    void fetchMediaBlob(uploaded, token, controller.signal)
      .then((blob) => {
        if (!live) return;
        objectUrl = URL.createObjectURL(blob);
        setImage({ id: uploaded, token, url: objectUrl });
      })
      .catch(() => undefined);
    return () => {
      live = false;
      controller.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [uploaded, token]);
  const linked =
    kind === "image" && checked && media.link ? webLink(media.link) : null;
  const uploadedUrl =
    image && image.id === uploaded && image.token === token ? image.url : null;
  const shown = uploadedUrl ?? linked;
  if (shown) return <img className="wa-header-media" src={shown} alt="" />;
  return (
    <div className="wa-header-media wa-header-placeholder">
      <span>
        {kind === "image" ? "Image" : kind === "video" ? "Video" : "Document"}
      </span>
      <small>
        {media.id ? `Media ${media.id}` : `From ${linkHost(media.link ?? "")}`}
      </small>
    </div>
  );
}

function linkHost(link: string) {
  try {
    return new URL(link).host;
  } catch {
    return link;
  }
}

// Business-supplied URLs open only as plain web links, never as script URLs.
export function webLink(url: string): string | null {
  try {
    const parsed = new URL(url);
    return ["http:", "https:"].includes(parsed.protocol) ? parsed.href : null;
  } catch {
    return null;
  }
}

/** Whether a message draws parts under its bubble: reply buttons or carousel cards. */
export function hasPartsBelow(message: Message) {
  if (message.rich?.type !== "interactive") return false;
  const type = message.rich.data.type;
  return type === "button" || type === "carousel";
}

/**
 * WhatsApp draws reply buttons as pills under the bubble and carousel cards as a
 * row that scrolls sideways under it.
 */
export function PartsBelow({
  message,
  disabled,
  reply,
  token,
}: {
  message: Message;
  disabled: boolean;
  reply: Reply;
  token: string;
}) {
  if (message.rich?.type !== "interactive") return null;
  const action = message.rich.data.action;
  if ("buttons" in action) {
    const choose = (choice: Choice) =>
      void reply({
        type: "interactive",
        context: { message_id: message.id },
        interactive: { type: "button_reply", button_reply: choice },
      });
    return (
      <div className="wa-reply-buttons">
        {action.buttons.map((button) => (
          <button
            key={button.reply.id}
            type="button"
            disabled={disabled}
            onClick={() => choose(button.reply)}
          >
            {button.reply.title}
          </button>
        ))}
      </div>
    );
  }
  if ("cards" in action)
    return (
      <CarouselCards
        cards={action.cards}
        checked={message.status !== "accepted"}
        disabled={disabled}
        token={token}
        // WhatsApp reports a card's quick reply like a template's: a button message.
        tap={(choice) =>
          void reply({
            type: "button",
            context: { message_id: message.id },
            button: { payload: choice.id, text: choice.title },
          })
        }
      />
    );
  return null;
}

function CarouselCards({
  cards,
  checked,
  disabled,
  token,
  tap,
}: {
  cards: CarouselCard[];
  checked: boolean;
  disabled: boolean;
  token: string;
  tap: (choice: Choice) => void;
}) {
  return (
    <div className="wa-carousel" role="list" aria-label="Carousel cards">
      {[...cards]
        .sort((left, right) => left.card_index - right.card_index)
        .map((card) => (
          <article key={card.card_index} className="wa-card" role="listitem">
            {card.type === "product" ? (
              // Palomar keeps no inventory, so products are named by their retailer ID.
              <div className="wa-card-body">
                <strong>Product {card.action.product_retailer_id}</strong>
                <small>Catalog {card.action.catalog_id}</small>
              </div>
            ) : (
              <>
                <HeaderMediaView
                  kind={card.header.type}
                  media={
                    card.header.type === "image"
                      ? card.header.image
                      : card.header.video
                  }
                  token={token}
                  checked={checked}
                />
                {card.body && (
                  <div className="wa-card-body">
                    <WhatsAppText text={card.body.text} />
                  </div>
                )}
                {"buttons" in card.action ? (
                  card.action.buttons.map((button) => (
                    <button
                      key={button.quick_reply.id}
                      type="button"
                      className="wa-action"
                      disabled={disabled}
                      onClick={() => tap(button.quick_reply)}
                    >
                      <ActionIcon kind="reply" />
                      {button.quick_reply.title}
                    </button>
                  ))
                ) : webLink(card.action.parameters.url) ? (
                  <a
                    className="wa-action"
                    href={webLink(card.action.parameters.url) ?? undefined}
                    target="_blank"
                    rel="noreferrer noopener"
                  >
                    <ActionIcon kind="link" />
                    {card.action.parameters.display_text}
                  </a>
                ) : (
                  <span className="wa-action">
                    {card.action.parameters.display_text}
                  </span>
                )}
              </>
            )}
          </article>
        ))}
    </div>
  );
}
