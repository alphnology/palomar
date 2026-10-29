import { useState } from "react";
import type { FormEvent } from "react";
import type { MediaKind, Snapshot } from "../../protocol";

export function mediaKind(mime: string): MediaKind | null {
  const type = mime.split(";")[0]?.trim();
  if (type === "image/webp") return "sticker";
  if (type === "image/png" || type === "image/jpeg") return "image";
  if (type?.startsWith("audio/")) return "audio";
  if (type?.startsWith("video/")) return "video";
  if (type === "text/plain" || type?.startsWith("application/"))
    return "document";
  return null;
}
export function mediaSendPayload(
  kind: MediaKind,
  id: string,
  to: string,
  caption: string,
  filename: string,
) {
  return {
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to,
    type: kind,
    [kind]: {
      id,
      ...(["image", "video", "document"].includes(kind) && caption
        ? { caption }
        : {}),
      ...(kind === "document" && filename ? { filename } : {}),
    },
  };
}

export function MediaSender({
  state,
  disabled,
  send,
}: {
  state: Snapshot | null;
  disabled: boolean;
  send: (phone: string, body: unknown) => Promise<void>;
}) {
  const [selected, setSelected] = useState("");
  const [phoneId, setPhoneId] = useState("");
  const [recipient, setRecipient] = useState("15551230001");
  const [caption, setCaption] = useState("");
  const [filename, setFilename] = useState("");
  const media = selected ? state?.data.media[selected] : undefined;
  const kind = media ? mediaKind(media.mime_type) : null;
  const phone =
    state?.data.phone_numbers[phoneId] ??
    (media ? state?.data.phone_numbers[media.phone_number_id] : undefined);
  const eligible =
    media &&
    phone &&
    phone.id === media.phone_number_id &&
    state?.data.phone_settings[phone.id]?.registration === "registered";
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (media && phone && kind && eligible)
      await send(
        phone.id,
        mediaSendPayload(kind, media.id, recipient, caption, filename),
      );
  }
  return (
    <details className="quick-send">
      <summary>Send uploaded media</summary>
      <p className="muted">
        Choose an uploaded file owned by the sending number. Media messages use
        the free-form service window. External URLs are not supported.
      </p>
      <form onSubmit={(event) => void submit(event)}>
        <div className="send-fields">
          <label>
            Uploaded media
            <select
              value={selected}
              onChange={(event) => {
                setSelected(event.target.value);
                setCaption("");
                setFilename("");
              }}
              disabled={disabled}
            >
              {!media && (
                <option value={selected}>
                  {selected
                    ? "Selected file is unavailable"
                    : "Choose an uploaded file"}
                </option>
              )}
              {Object.values(state?.data.media ?? {}).map((file) => (
                <option value={file.id} key={file.id}>
                  {file.filename} · {file.mime_type}
                </option>
              ))}
            </select>
          </label>
          <label>
            Media recipient
            <input
              required
              inputMode="tel"
              maxLength={16}
              value={recipient}
              onChange={(event) => setRecipient(event.target.value)}
              disabled={disabled}
            />
          </label>
          <label>
            Media sending number
            <select
              value={phone?.id ?? ""}
              onChange={(event) => setPhoneId(event.target.value)}
              disabled={disabled}
            >
              {Object.values(state?.data.phone_numbers ?? {}).map((phone) => (
                <option key={phone.id} value={phone.id}>
                  {phone.verified_name}
                </option>
              ))}
            </select>
          </label>
          {kind && ["image", "video", "document"].includes(kind) && (
            <label>
              Media caption
              <input
                maxLength={1024}
                value={caption}
                onChange={(event) => setCaption(event.target.value)}
                disabled={disabled}
              />
            </label>
          )}
          {kind === "document" && (
            <label>
              Document filename (optional)
              <input
                maxLength={255}
                value={filename}
                onChange={(event) => setFilename(event.target.value)}
                disabled={disabled}
                placeholder={media?.filename}
              />
            </label>
          )}
        </div>
        {kind && <p className="muted">Message type: {kind}</p>}
        {media && !eligible && (
          <p className="notice">
            Register the file's owning business number and select it to send.
          </p>
        )}
        <button className="primary" disabled={disabled || !eligible || !kind}>
          Send media message
        </button>
      </form>
    </details>
  );
}
