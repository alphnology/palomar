import { useEffect, useRef, useState } from "react";
import { fetchMediaBlob } from "../../lib/api/media";
import type { SentMedia } from "../../protocol";

export function MediaAttachment({
  media,
  token,
  available,
  active,
  disabled,
  activate,
  deactivate,
  onPlaying,
  playbackError,
  retryPlayback,
}: {
  media: SentMedia;
  token: string;
  available: boolean;
  active: boolean;
  disabled: boolean;
  activate: () => void;
  /** Closes the loaded preview from its top-right corner; omitted, it has no close. */
  deactivate?: () => void;
  onPlaying?: () => void;
  playbackError?: string;
  retryPlayback?: () => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  // The close button unmounts with the preview; hand focus back to what opened it.
  useEffect(() => {
    if (!active && restoreFocus.current) {
      restoreFocus.current = false;
      trigger.current?.focus();
    }
  }, [active]);
  // Linked media plays from its own link once Palomar has downloaded and checked it.
  const linked = media.link !== undefined;
  const fetching = linked && media.mime_type === "";
  // WhatsApp with auto-download off: a file card, or the picture once loaded.
  const picture =
    active && (media.kind === "image" || media.kind === "sticker");
  return (
    <div className={`media-attachment media-${media.kind}`}>
      <div className="wa-file" hidden={picture}>
        <span className="wa-file-icon" aria-hidden="true">
          {fileBadge(media)}
        </span>
        <span>
          <strong>{media.filename}</strong>
          {fetching ? (
            <small>Downloading from its link…</small>
          ) : (
            <small>
              {media.mime_type} · {media.file_size.toLocaleString()} bytes
            </small>
          )}
        </span>
      </div>
      {linked && (
        <small className="media-link">
          From{" "}
          <a href={media.link} target="_blank" rel="noreferrer noopener">
            {linkHost(media.link!)}
          </a>
        </small>
      )}
      {fetching ? null : !available && !linked ? (
        <p role="status">
          Attachment unavailable: the uploaded file was deleted or state was
          reset.
        </p>
      ) : active ? (
        <div className="media-preview">
          <LoadedAttachment
            key={media.link ?? media.id}
            media={media}
            token={token}
            onPlaying={onPlaying}
          />
          {deactivate && (
            <button
              type="button"
              className="media-preview-close"
              aria-label={`Close preview of ${media.filename}`}
              title="Close preview"
              onClick={() => {
                restoreFocus.current = true;
                deactivate();
              }}
            >
              <span aria-hidden="true">×</span>
            </button>
          )}
        </div>
      ) : (
        <button
          ref={trigger}
          type="button"
          disabled={disabled}
          onClick={activate}
        >
          {media.kind === "document"
            ? "Load document download"
            : "Preview attachment"}
        </button>
      )}
      {playbackError && (
        <div>
          <p role="alert">Could not report voice playback: {playbackError}</p>
          {retryPlayback && (
            <button type="button" disabled={disabled} onClick={retryPlayback}>
              Retry playback report
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** The short label WhatsApp puts on a file's icon: its extension, or its kind. */
function fileBadge(media: SentMedia) {
  const extension = /\.([a-z0-9]{1,4})$/i.exec(media.filename)?.[1];
  if (media.kind === "document" && extension) return extension.toUpperCase();
  return media.kind === "image"
    ? "IMG"
    : media.kind === "sticker"
      ? "STK"
      : media.kind === "audio"
        ? "AUD"
        : media.kind === "video"
          ? "VID"
          : "DOC";
}

function linkHost(link: string) {
  try {
    return new URL(link).host;
  } catch {
    return link;
  }
}

function LoadedAttachment({
  media,
  token,
  onPlaying,
}: {
  media: SentMedia;
  token: string;
  onPlaying?: () => void;
}) {
  const [credential] = useState(token);
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setUrl(null);
    setError(null);
    if (media.link !== undefined) {
      setUrl(media.link);
      return;
    }
    const controller = new AbortController();
    let objectUrl: string | undefined;
    let live = true;
    void fetchMediaBlob(media.id, credential, controller.signal)
      .then((blob) => {
        if (!live) return;
        objectUrl = URL.createObjectURL(blob);
        setUrl(objectUrl);
      })
      .catch((error) => {
        if (live)
          setError(
            error instanceof Error
              ? error.message
              : "Could not load the attachment.",
          );
      });
    return () => {
      live = false;
      controller.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [media.id, media.link, credential]);
  if (error && !url) return <p role="alert">{error}</p>;
  if (!url) return <p role="status">Loading attachment…</p>;
  return (
    <>
      {error && <p role="alert">{error}</p>}
      {!error && (media.kind === "image" || media.kind === "sticker") && (
        <img
          src={url}
          alt={media.filename}
          onError={() =>
            setError(
              "The browser could not decode this image. Download the file to inspect it.",
            )
          }
        />
      )}
      {!error && media.kind === "audio" && (
        <audio
          onPlaying={onPlaying}
          controls
          src={url}
          preload="metadata"
          aria-label={media.filename}
          onError={() =>
            setError(
              "The browser could not decode this audio. Download the file to inspect it.",
            )
          }
        />
      )}
      {!error && media.kind === "video" && (
        <video
          controls
          src={url}
          preload="metadata"
          aria-label={media.filename}
          onError={() =>
            setError(
              "The browser could not decode this video. Download the file to inspect it.",
            )
          }
        />
      )}
      <a href={url} download={media.filename}>
        Download {media.filename}
      </a>
    </>
  );
}
