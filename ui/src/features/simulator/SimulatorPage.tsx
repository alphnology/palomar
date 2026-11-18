import { useCredential } from "../../state/credentials";
import { useRef, useState } from "react";
import { Button } from "../../components/ui/Primitives";
import { ChatPhone } from "../messaging/ChatPhone";
import { SessionManager } from "./SessionManager";
import type { LiveModel } from "../../state/model";

/** Side-by-side phones stop being useful past a few users; focus the first instead. */
export const SIDE_BY_SIDE_LIMIT = 3;
const SEARCH_THRESHOLD = 6;

/** Names match by text; numbers match by digits only when the query looks like a number. */
export function matchesSession(
  session: { name: string; wa_id: string },
  search: string,
): boolean {
  const query = search.trim().toLowerCase();
  if (!query) return true;
  if (session.name.toLowerCase().includes(query)) return true;
  const digits = query.replace(/\D/g, "");
  return /^[\d\s()+-]+$/.test(query)
    ? digits.length > 0 && session.wa_id.includes(digits)
    : session.wa_id.includes(query);
}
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
  // null follows the default view; "all" is an explicit side-by-side choice.
  const [selected, setSelected] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const activeSelected =
    selected && selected !== "all" && state?.data.sessions[selected]
      ? selected
      : selected !== "all" && sessions.length > SIDE_BY_SIDE_LIMIT
        ? (sessions[0]?.wa_id ?? null)
        : null;
  // A hidden search box must not keep filtering, e.g. after users drop to the threshold.
  const searchable = sessions.length > SEARCH_THRESHOLD;
  const query = searchable ? search.trim() : "";
  const listed = sessions.filter((session) => matchesSession(session, query));
  const [mediaToken, setMediaToken] = useCredential();
  const [previewMessage, setPreviewMessage] = useState<string | null>(null);
  const previewAccess = useRef<HTMLElement>(null);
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
      <details className="panel simulator-settings simulator-fold">
        <summary>Manage simulated users</summary>
        <SessionManager state={state} connected={connected} />
      </details>
      <div className="simulator-layout">
        <aside className="panel session-rail">
          <h2>Simulated users</h2>
          <p className="muted">Choose a user, or see them side by side.</p>
          {searchable && (
            <label className="session-search">
              <span className="sr-only">Search simulated users</span>
              <input
                type="search"
                placeholder="Search name or number"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
              />
            </label>
          )}
          <button
            className={`session-choice ${activeSelected === null ? "selected" : ""}`}
            onClick={() => setSelected("all")}
            aria-pressed={activeSelected === null}
          >
            All users <span>{sessions.length}</span>
          </button>
          {listed.map((session) => (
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
          {query && listed.length === 0 && (
            <p className="muted">No users match “{search.trim()}”.</p>
          )}
          <p className="rail-note">
            Toggle users online or offline. Delivery waits while a simulated
            user is offline.
          </p>
          {/* Preview access sits with the users it serves, not above the list. */}
          {state?.data.messages.some((message) => message.media) && (
            <div className="media-preview-settings">
              <details className="simulator-fold">
                <summary ref={previewAccess}>Attachment preview access</summary>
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
              {previewMessage && (
                <Button
                  onClick={() => {
                    setPreviewMessage(null);
                    // The button unmounts itself; keep keyboard focus nearby.
                    previewAccess.current?.focus();
                  }}
                >
                  Close attachment preview
                </Button>
              )}
            </div>
          )}
        </aside>
        <div className={`phones${activeSelected ? " is-focused" : ""}`}>
          {state &&
            sessions
              .filter(
                (session) =>
                  activeSelected === null || activeSelected === session.wa_id,
              )
              .map((session) => (
                <ChatPhone
                  key={`${session.wa_id}:${qr?.code ?? "default"}`}
                  session={session}
                  // Every visible phone announces arrivals, including side by side.
                  announce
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
