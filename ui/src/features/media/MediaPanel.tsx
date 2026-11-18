import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import {
  Button,
  ConfirmButton,
  Field,
  FileDropzone,
  FormActions,
  FormGrid,
  ResultNotice,
} from "../../components/ui/Primitives";
import { readJson } from "../../lib/api/client";
import { resultId } from "../../lib/api/messages";
import { useCredential } from "../../state/credentials";
import { request as fetch } from "../../lib/api/client";
import { fetchMediaBlob } from "../../lib/api/media";
export { mediaDownloadPath } from "../../lib/api/media";
import { MediaSender } from "./MediaSender";
import { useState } from "react";
import type { FormEvent } from "react";
import type { Media, Snapshot } from "../../protocol";

export function MediaPanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [token, setToken] = useCredential(state?.data.waba_id);
  const [file, setFile] = useState<File | null>(null);
  const [mime, setMime] = useState("");
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const phone = resolvePhone(state?.data.phone_numbers ?? {}, phoneId);
  async function action(
    work: () => Promise<string | { text: string; id?: string }>,
  ) {
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      const result = await work();
      setNotice(typeof result === "string" ? { text: result } : result);
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not reach the emulator.",
      );
    } finally {
      setPending(false);
    }
  }
  function request(path: string, init?: RequestInit) {
    const headers = new Headers(init?.headers);
    headers.set("Authorization", `Bearer ${token}`);
    return fetch(path, {
      ...init,
      headers,
      signal: AbortSignal.timeout(30000),
    });
  }
  function upload(event: FormEvent) {
    event.preventDefault();
    void action(async () => {
      if (!phone || !file)
        throw new Error("Choose a file and wait for a business number.");
      const body = new FormData();
      body.set("messaging_product", "whatsapp");
      body.set("file", file);
      if (mime.trim()) body.set("type", mime.trim());
      const response = await request(`/v26.0/${phone.id}/media`, {
        method: "POST",
        body,
      });
      setFile(null);
      setMime("");
      return {
        text: "Media uploaded. Use this media ID in Graph sends; files are kept until deletion or reset.",
        id: resultId(await readJson(response)),
      };
    });
  }
  async function download(media: Media) {
    const url = URL.createObjectURL(await fetchMediaBlob(media.id, token));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = media.filename;
    document.body.append(anchor);
    anchor.click();
    anchor.remove();
    // Give the browser time to consume the object URL before releasing the blob.
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return `Downloaded ${media.filename}.`;
  }
  const disabled = !connected || pending;
  return (
    <section className="panel request-panel">
      <div className="panel-heading">
        <h2>Media library</h2>
        <span className="tag">GRAPH API</span>
      </div>
      <p className="muted">
        Upload, download, delete, and send local files by media ID. Reset
        removes all files.
      </p>
      <form className="media-upload" onSubmit={upload}>
        <FormGrid>
          <PhonePicker
            label="Upload business number"
            phones={Object.values(state?.data.phone_numbers ?? {})}
            value={phoneId ?? phone?.id}
            onChange={setPhoneId}
            disabled={disabled}
          />
          <Field label="Media access token">
            <input
              type="password"
              autoComplete="off"
              value={token}
              onChange={(event) => setToken(event.target.value)}
              disabled={disabled}
              required
            />
          </Field>
          <FileDropzone
            label="File"
            file={file}
            disabled={disabled}
            hint="One file per upload. Images, audio, video, stickers, and documents."
            onFile={(selected) => {
              setFile(selected);
              setMime(selected?.type ?? "");
              setNotice(null);
            }}
          />
          <Field
            label="MIME type"
            hint="Detected from the file. Edit it to store a different type."
          >
            <input
              placeholder="text/plain"
              value={mime}
              onChange={(event) => setMime(event.target.value)}
              disabled={disabled}
              required
            />
          </Field>
        </FormGrid>
        <FormActions>
          <Button variant="primary" disabled={disabled || !file || !phone}>
            {pending ? "Working…" : "Upload media"}
          </Button>
          {!file && !disabled && (
            <small className="field-hint">Choose a file to upload.</small>
          )}
        </FormActions>
      </form>
      <MediaSender
        state={state}
        disabled={disabled}
        send={(phone, body) =>
          action(async () => {
            const response = await request(`/v26.0/${phone}/messages`, {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify(body),
            });
            return {
              text: "Media message accepted. Watch delivery in the simulator and webhook journal.",
              id: resultId(await readJson(response)),
            };
          })
        }
      />
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
      {notice && <ResultNotice {...notice} />}
      <div className="table-scroll">
        <table>
          <caption className="sr-only">Uploaded media files</caption>
          <thead>
            <tr>
              <th>File</th>
              <th>Type / bytes</th>
              <th>Media ID / SHA-256</th>
              <th>Actions</th>
            </tr>
          </thead>
          <tbody>
            {Object.values(state?.data.media ?? {}).map((media) => (
              <tr key={media.id}>
                <td>{media.filename}</td>
                <td>
                  {media.mime_type}
                  <br />
                  {media.file_size.toLocaleString()} bytes
                </td>
                <td>
                  <code>{media.id}</code>
                  <br />
                  <code>{media.sha256}</code>
                </td>
                <td>
                  <Button
                    disabled={disabled}
                    aria-label={`Download ${media.filename}`}
                    onClick={() => void action(() => download(media))}
                  >
                    Download
                  </Button>{" "}
                  <ConfirmButton
                    disabled={disabled}
                    aria-label={`Delete ${media.filename}`}
                    title="Delete media?"
                    description={`Delete ${media.filename} (${media.id})? Messages that reference it will show the attachment as unavailable.`}
                    confirmLabel="Delete media"
                    cancelLabel="Keep media"
                    onConfirm={() =>
                      action(async () => {
                        await request(`/v26.0/${media.id}`, {
                          method: "DELETE",
                        });
                        return `Deleted ${media.filename}.`;
                      })
                    }
                  >
                    Delete
                  </ConfirmButton>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {Object.keys(state?.data.media ?? {}).length === 0 && (
        <p className="empty">
          No uploaded files yet. Try a text document, image, audio clip, or
          video.
        </p>
      )}
    </section>
  );
}
