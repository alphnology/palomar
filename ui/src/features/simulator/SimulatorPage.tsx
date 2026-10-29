import { useCredential } from "../../state/credentials";
import { useState } from "react";
import { ChatPhone } from "../messaging/ChatPhone";
import { SessionManager } from "./SessionManager";
import type { LiveModel } from "../../state/model";
export function Simulator({
  model,
  connected = false,
  initialWabaId,
}: {
  model: LiveModel;
  connected?: boolean;
  initialWabaId?: string;
}) {
  const state = model.snapshot;
  const sessions = state ? Object.values(state.data.sessions) : [];
  const requestedQr =
    typeof window === "undefined"
      ? null
      : new URLSearchParams(window.location.search).get("qr");
  const qr = requestedQr ? state?.data.qr_codes[requestedQr] : undefined;
  const [selected, setSelected] = useState<string | null>(null);
  const activeSelected =
    selected && state?.data.sessions[selected] ? selected : null;
  const [mediaToken, setMediaToken] = useCredential();
  const [previewMessage, setPreviewMessage] = useState<string | null>(null);
  return (
    <>
      <div className="section-title">
        <div>
          <p className="eyebrow">THE OTHER SIDE OF THE CONVERSATION</p>
          <h1>User simulator</h1>
          <p className="subtitle">
            Test your business conversations from the user’s side.
          </p>
        </div>
        <span className="tag">{sessions.length} simulated users</span>
      </div>
      {requestedQr && state && (
        <p className="notice" role="status">
          {qr
            ? "Local QR preview: choose a user and send the prefilled message when ready."
            : "This QR preview link is unavailable. It may have been deleted or state was reset."}
        </p>
      )}
      {state?.data.messages.some((message) => message.media) && (
        <section className="panel quick-send media-preview-settings">
          <details>
            <summary>Attachment preview access</summary>
            <label>
              Attachment access token
              <input
                type="password"
                autoComplete="off"
                value={mediaToken}
                onChange={(event) => setMediaToken(event.target.value)}
              />
            </label>
            <p className="muted">
              Load previews on demand. One attachment is loaded at a time;
              credentials stay out of URLs.
            </p>
          </details>
          <button
            disabled={!previewMessage}
            onClick={() => setPreviewMessage(null)}
          >
            Close attachment preview
          </button>
        </section>
      )}
      <details className="panel simulator-settings">
        <summary>Manage simulated users</summary>
        <SessionManager state={state} connected={connected} />
      </details>
      <div className="simulator-layout">
        <aside className="panel session-rail">
          <h2>Simulated users</h2>
          <p className="muted">Choose a user, or see them side by side.</p>
          <button
            className={`session-choice ${activeSelected === null ? "selected" : ""}`}
            onClick={() => setSelected(null)}
            aria-pressed={activeSelected === null}
          >
            All users <span>{sessions.length}</span>
          </button>
          {sessions.map((session) => (
            <button
              key={session.wa_id}
              className={`session-choice ${activeSelected === session.wa_id ? "selected" : ""}`}
              onClick={() => setSelected(session.wa_id)}
              aria-pressed={activeSelected === session.wa_id}
            >
              <span className="avatar">{session.name.slice(0, 1)}</span>
              <span>
                {session.name}
                <small>+{session.wa_id}</small>
              </span>
              <span
                className={`dot ${session.online ? "online" : ""}`}
                aria-label={session.online ? "Online" : "Offline"}
              />
            </button>
          ))}
          <p className="rail-note">
            Toggle users online or offline. Delivery waits while a simulated
            user is offline.
          </p>
        </aside>
        <div className={`phones${activeSelected ? " is-focused" : ""}`}>
          {state &&
            sessions
              .filter(
                (session) =>
                  selected === null ||
                  !state.data.sessions[selected] ||
                  activeSelected === session.wa_id,
              )
              .map((session) => (
                <ChatPhone
                  key={`${session.wa_id}:${qr?.code ?? "default"}`}
                  session={session}
                  announce={activeSelected === session.wa_id}
                  historyVersion={`${model.snapshotVersion}`}
                  prefill={qr?.prefilled_message}
                  mediaToken={mediaToken}
                  previewMessage={previewMessage}
                  onPreview={setPreviewMessage}
                  initialPhoneId={
                    qr?.phone_number_id ??
                    Object.values(state.data.phone_numbers).find(
                      (phone) => phone.waba_id === initialWabaId,
                    )?.id
                  }
                  state={state}
                  connected={connected}
                />
              ))}
          {!state && <p className="empty">Waiting for simulated users…</p>}
        </div>
      </div>
    </>
  );
}
