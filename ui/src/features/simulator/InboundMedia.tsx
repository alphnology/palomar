import { Button } from "../../components/ui/Primitives";
import { useRef, useState } from "react";
import { mediaKind, mediaSendPayload } from "../media/MediaSender";
import type { Snapshot } from "../../protocol";

export function InboundMedia({
  state,
  phone,
  recipient,
  disabled,
  send,
}: {
  state: Snapshot;
  phone: string;
  recipient: string;
  disabled: boolean;
  send: (payload: unknown) => Promise<boolean>;
}) {
  const revision = useRef(0);
  const scope = `${phone}:${recipient}`;
  const currentScope = useRef(scope);
  currentScope.current = scope;
  const [selected, setSelected] = useState("");
  const [caption, setCaption] = useState("");
  const file = state.data.media[selected];
  const kind = file ? mediaKind(file.mime_type) : null;
  const eligible = file?.phone_number_id === phone;
  return (
    <details className="quick-send inbound-media">
      <summary>Send an attachment as this user</summary>
      <p className="muted">
        Send a file from your computer with the paperclip, or choose one already
        uploaded in the portal to add a caption. The bot receives a signed media
        webhook.
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (eligible && kind && file) {
            const version = revision.current;
            void send({
              ...mediaSendPayload(kind, file.id, recipient, caption, ""),
              phone_number_id: phone,
            }).then((ok) => {
              if (
                ok &&
                version === revision.current &&
                currentScope.current === scope
              ) {
                setSelected("");
                setCaption("");
              }
            });
          }
        }}
      >
        <label>
          Inbound attachment
          <select
            disabled={disabled}
            value={eligible ? selected : ""}
            onChange={(event) => {
              revision.current += 1;
              setSelected(event.target.value);
              setCaption("");
            }}
          >
            <option value="">Choose uploaded media</option>
            {Object.values(state.data.media)
              .filter((media) => media.phone_number_id === phone)
              .map((media) => (
                <option key={media.id} value={media.id}>
                  {media.filename}
                </option>
              ))}
          </select>
        </label>
        {kind && ["image", "video", "document"].includes(kind) && (
          <label>
            Attachment caption
            <input
              value={caption}
              onChange={(event) => {
                revision.current += 1;
                setCaption(event.target.value);
              }}
              maxLength={1024}
              disabled={disabled}
            />
          </label>
        )}
        <Button disabled={disabled || !eligible || !kind}>
          Send attachment
        </Button>
      </form>
    </details>
  );
}
