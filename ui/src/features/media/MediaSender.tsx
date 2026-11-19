import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Button, Choices, formatBytes } from "../../components/ui/Primitives";
import { useState } from "react";
import type { FormEvent } from "react";
import type { MediaKind, Snapshot } from "../../protocol";
import { Form } from "../../components/ui/Form";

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
  source: "id" | "link" = "id",
) {
  return {
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to,
    type: kind,
    [kind]: {
      [source]: id,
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
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [recipient, setRecipient] = useState("15551230001");
  const [caption, setCaption] = useState("");
  const [filename, setFilename] = useState("");
  const media = selected ? state?.data.media[selected] : undefined;
  const kind = media ? mediaKind(media.mime_type) : null;
  const phone = resolvePhone(
    state?.data.phone_numbers ?? {},
    phoneId,
    media?.phone_number_id,
  );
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
    <details className="quick-send disclosure">
      <summary>Send uploaded media</summary>
      <p className="muted">
        Choose an uploaded file owned by the sending number. Media messages use
        the free-form service window. To send a file hosted elsewhere, use Send
        media from a link.
      </p>
      <Form onSubmit={(event) => void submit(event)}>
        <div className="send-fields">
          <Choices
            label="Uploaded media"
            value={selected}
            onChange={(value) => {
              setSelected(value);
              setCaption("");
              setFilename("");
            }}
            disabled={disabled}
            empty="No uploads yet. Upload a file above to send it."
            missing="The selected file is no longer available."
            choices={Object.values(state?.data.media ?? {}).map((file) => ({
              value: file.id,
              title: file.filename,
              detail: `${file.mime_type} · ${formatBytes(file.file_size)}`,
              meta:
                state?.data.phone_numbers[file.phone_number_id]
                  ?.display_phone_number ?? "Unknown number",
            }))}
          />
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
          <PhonePicker
            label="Media sending number"
            phones={Object.values(state?.data.phone_numbers ?? {})}
            value={phoneId ?? phone?.id}
            onChange={setPhoneId}
            disabled={disabled}
          />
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
        <Button variant="primary" disabled={disabled || !eligible || !kind}>
          Send media message
        </Button>
      </Form>
    </details>
  );
}

const LINK_KINDS: { value: MediaKind; label: string }[] = [
  { value: "image", label: "Image (JPEG or PNG)" },
  { value: "video", label: "Video (MP4 or 3GPP)" },
  { value: "audio", label: "Audio" },
  { value: "document", label: "Document (PDF, text or Office)" },
  { value: "sticker", label: "Sticker (WebP)" },
];

/** Send a hosted file by `link`; Palomar downloads it before the message is sent. */
export function LinkSender({
  state,
  disabled,
  send,
}: {
  state: Snapshot | null;
  disabled: boolean;
  send: (phone: string, body: unknown) => Promise<void>;
}) {
  const [kind, setKind] = useState<MediaKind>("image");
  const [link, setLink] = useState("");
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [recipient, setRecipient] = useState("15551230001");
  const [caption, setCaption] = useState("");
  const [filename, setFilename] = useState("");
  const phone = resolvePhone(state?.data.phone_numbers ?? {}, phoneId);
  const registered =
    !!phone &&
    state?.data.phone_settings[phone.id]?.registration === "registered";
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (phone && registered)
      await send(
        phone.id,
        mediaSendPayload(
          kind,
          link.trim(),
          recipient,
          caption,
          filename,
          "link",
        ),
      );
  }
  return (
    <details className="quick-send disclosure">
      <summary>Send media from a link</summary>
      <p className="muted">
        Palomar downloads the link before sending, as WhatsApp does. If the file
        can&apos;t be downloaded or isn&apos;t the right type, the message fails
        with error 131053.
      </p>
      <Form onSubmit={(event) => void submit(event)}>
        <div className="send-fields">
          <label>
            Media type
            <select
              value={kind}
              onChange={(event) => setKind(event.target.value as MediaKind)}
              disabled={disabled}
            >
              {LINK_KINDS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Link
            <input
              required
              type="url"
              maxLength={2048}
              placeholder="https://example.com/photo.png"
              value={link}
              onChange={(event) => setLink(event.target.value)}
              disabled={disabled}
            />
          </label>
          <label>
            Link recipient
            <input
              required
              inputMode="tel"
              maxLength={16}
              value={recipient}
              onChange={(event) => setRecipient(event.target.value)}
              disabled={disabled}
            />
          </label>
          <PhonePicker
            label="Link sending number"
            phones={Object.values(state?.data.phone_numbers ?? {})}
            value={phoneId ?? phone?.id}
            onChange={setPhoneId}
            disabled={disabled}
          />
          {["image", "video", "document"].includes(kind) && (
            <label>
              Link caption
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
              Link document filename (optional)
              <input
                maxLength={255}
                value={filename}
                onChange={(event) => setFilename(event.target.value)}
                disabled={disabled}
              />
            </label>
          )}
        </div>
        {phone && !registered && (
          <p className="notice">Register the sending number to send.</p>
        )}
        <Button variant="primary" disabled={disabled || !registered}>
          Send from link
        </Button>
      </Form>
    </details>
  );
}
