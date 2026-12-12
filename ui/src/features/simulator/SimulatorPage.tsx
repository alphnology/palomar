import { useCredential } from "../../state/credentials";
import { useState } from "react";
import { PAGE_SIZE, ShowMore } from "../../components/ui/Primitives";
import { ChatPhone } from "../messaging/ChatPhone";
import { SessionManager } from "./SessionManager";
import { ConversationDetails } from "./ConversationDetails";
import { callLabel, sessionCall } from "./CallControl";
import type { LiveModel } from "../../state/model";

/** Side-by-side phones stop being useful past a few users; focus the first instead. */
export const SIDE_BY_SIDE_LIMIT = 3;
/** Each phone is a full chat; more than this side by side is unreadable and slow. */
export const SIDE_BY_SIDE_MAX = 8;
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
  const [railLimit, setRailLimit] = useState(PAGE_SIZE);
  // A hidden search box must not keep filtering, e.g. after users drop to the threshold.
  const searchable = sessions.length > SEARCH_THRESHOLD;
  const query = searchable ? search.trim() : "";
  const listed = sessions.filter((session) => matchesSession(session, query));
  // Side by side shows every user, or the search matches, while they stay few enough.
  const compared = query ? listed : sessions;
  const comparable = compared.length > 0 && compared.length <= SIDE_BY_SIDE_MAX;
  const activeSelected =
    selected && selected !== "all" && state?.data.sessions[selected]
      ? selected
      : selected === "all" && comparable
        ? null
        : selected === "all" || sessions.length > SIDE_BY_SIDE_LIMIT
          ? ((listed[0] ?? sessions[0])?.wa_id ?? null)
          : null;
  const initialPhoneId = state
    ? Object.values(state.data.phone_numbers).find(
        (phone) => phone.waba_id === initialWabaId,
      )?.id
    : undefined;
  const [mediaToken, setMediaToken] = useCredential();
  const [previewMessage, setPreviewMessage] = useState<string | null>(null);
  return (
    <>
      <div className="section-title">
        <div>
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
                placeholder="Search users"
                value={search}
                onChange={(event) => {
                  setSearch(event.target.value);
                  setRailLimit(PAGE_SIZE);
                }}
              />
            </label>
          )}
          {comparable ? (
            <button
              className={`session-choice ${activeSelected === null ? "selected" : ""}`}
              onClick={() => setSelected("all")}
              aria-pressed={activeSelected === null}
            >
              {query ? "Matches side by side" : "All users"}{" "}
              <span>{compared.length}</span>
            </button>
          ) : (
            <p className="muted side-by-side-hint">
              Search to narrow the list to {SIDE_BY_SIDE_MAX} or fewer users to
              see them side by side.
            </p>
          )}
          <div className="session-list">
            {listed.slice(0, railLimit).map((session) => (
              <button
                key={session.wa_id}
                className={`session-choice ${activeSelected === session.wa_id ? "selected" : ""}`}
                onClick={() => setSelected(session.wa_id)}
                aria-pressed={activeSelected === session.wa_id}
              >
                <span className="avatar">{session.name.slice(0, 1)}</span>
                <span>
                  {session.name}
                  <small>
                    +{session.wa_id}
                    <SessionCallNote state={state} waId={session.wa_id} />
                  </small>
                </span>
                <span
                  className={`dot ${session.online ? "online" : ""}`}
                  aria-label={session.online ? "Online" : "Offline"}
                />
              </button>
            ))}
          </div>
          <ShowMore
            shown={Math.min(railLimit, listed.length)}
            total={listed.length}
            noun="users"
            onMore={() => setRailLimit(railLimit + PAGE_SIZE)}
          />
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
                  Load previews on demand. One attachment is loaded at a time,
                  and closes from its own corner; credentials stay out of URLs.
                </p>
              </details>
            </div>
          )}
        </aside>
        <div className={`phones${activeSelected ? " is-focused" : ""}`}>
          {state &&
            (activeSelected === null
              ? compared
              : sessions.filter((session) => session.wa_id === activeSelected)
            ).map((session) => (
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
                initialPhoneId={qr?.phone_number_id ?? initialPhoneId}
                state={state}
                connected={connected}
              />
            ))}
          {/* Wide screens show who the focused user talks to beside the phone. */}
          {state && activeSelected && state.data.sessions[activeSelected] && (
            <ConversationDetails
              session={state.data.sessions[activeSelected]}
              state={state}
            />
          )}
          {!state && <p className="empty">Waiting for simulated users…</p>}
        </div>
      </div>
    </>
  );
}

/** A user's live call, shown under their number in the session list. */
export function SessionCallNote({
  state,
  waId,
}: {
  state: LiveModel["snapshot"];
  waId: string;
}) {
  const call = state && sessionCall(state, waId);
  return call ? <> · {callLabel(call)}</> : null;
}
