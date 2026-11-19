// One simulated user's WhatsApp on its own page: a browser view like WhatsApp Web, or a
// full-screen phone. The link chooses the user and account; the view follows the screen
// unless the link pins one.
import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import type { ConnectionStatus } from "../../state/live";
import type { LiveModel } from "../../state/model";
import type { ChatView, Route } from "../../app/router";
import { Link, useNavigation, userChatHref } from "../../app/router";
import { ChatPhone } from "../messaging/ChatPhone";
import { LongSelect } from "../../components/ui/LongSelect";
import { ThemeSwitch } from "../../components/ui/ThemeSwitch";
import { useCredential } from "../../state/credentials";
import { controlRequest } from "../../lib/api/client";
import { failure } from "../../lib/api/messages";

/** Below this width the phone layout reads better than two panes. */
const MOBILE_QUERY = "(max-width: 760px)";

function useScreenView(): ChatView {
  const [mobile, setMobile] = useState(
    () =>
      typeof window !== "undefined" &&
      "matchMedia" in window &&
      window.matchMedia(MOBILE_QUERY).matches,
  );
  useEffect(() => {
    if (!("matchMedia" in window)) return;
    const query = window.matchMedia(MOBILE_QUERY);
    const update = () => setMobile(query.matches);
    update();
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return mobile ? "mobile" : "web";
}

export function UserChat({
  route,
  model,
  status,
}: {
  route: Route;
  model: LiveModel;
  status: ConnectionStatus;
}) {
  const navigate = useNavigation();
  const screenView = useScreenView();
  const [mediaToken] = useCredential();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const state = model.snapshot;
  const waId = route.user ?? "";
  const session = state?.data.sessions[waId];
  const connected = status === "live";
  const view = route.view ?? screenView;
  const qrCode = route.qr;
  const qr = qrCode ? state?.data.qr_codes[qrCode] : undefined;

  if (!state)
    return (
      <Shell status={status}>
        <p className="user-chat-empty">Connecting to Palomar…</p>
      </Shell>
    );
  if (!session)
    return (
      <Shell status={status}>
        <div className="user-chat-empty">
          <h1>This simulated user isn’t available</h1>
          <p>
            +{waId} may have been deleted, or the instance was reset. Choose
            another user in the <Link href="/simulator">simulator</Link>, where
            you can also manage simulated users.
          </p>
        </div>
      </Shell>
    );

  if (route.waba && !state.data.wabas[route.waba])
    return (
      <Shell status={status}>
        <div className="user-chat-empty">
          <h1>This account isn’t available</h1>
          <p>
            Account {route.waba} may have been deleted, or the instance was
            reset. Choose another account in the{" "}
            <Link href="/simulator">simulator</Link>.
          </p>
        </div>
      </Shell>
    );

  // An explicit account wins; otherwise a QR chooses its owner before history does.
  const phones = state.data.phone_numbers;
  const qrPhone = qr ? phones[qr.phone_number_id] : undefined;
  const recent = [...state.data.messages]
    .reverse()
    .find(
      (message) => message.wa_id === waId && phones[message.phone_number_id],
    );
  const waba =
    route.waba ||
    qrPhone?.waba_id ||
    (recent ? phones[recent.phone_number_id]!.waba_id : state.data.waba_id);
  const scope = Object.values(phones).filter((phone) => phone.waba_id === waba);
  const initialPhone =
    route.phone && phones[route.phone]?.waba_id === waba
      ? route.phone
      : qrPhone?.waba_id === waba
        ? qrPhone.id
        : undefined;
  const go = (next: { waba?: string; view?: ChatView; phone?: string }) =>
    navigate(
      userChatHref(waId, {
        waba: next.waba ?? waba,
        view: next.view ?? route.view,
        phone: "phone" in next ? next.phone : route.phone,
        qr: qrCode,
      }),
      { replace: true },
    );

  async function toggleOnline() {
    setBusy(true);
    setError(null);
    try {
      await controlRequest(`/_palomar/sessions/${waId}`, "PATCH", {
        online: !session!.online,
      });
    } catch (problem) {
      setError(failure(problem));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Shell status={status} view={view}>
      <header className="user-chat-bar">
        <Link className="user-chat-brand" href="/simulator">
          <img src="/palomar-favicon.svg" alt="" />
          <span className="sr-only">Open the simulator</span>
        </Link>
        <div className="user-chat-identity">
          <strong>{session.name}</strong>
          <small>+{session.wa_id}</small>
        </div>
        <label className="user-chat-account">
          <span className="sr-only">Account</span>
          <LongSelect
            aria-label="Account"
            value={waba}
            compactValue
            disabled={!connected}
            onChange={(id) => go({ waba: id, phone: undefined })}
            options={Object.values(state.data.wabas).map((account) => ({
              value: account.id,
              label: account.name,
              detail: state.data.businesses[account.business_id]?.name,
            }))}
          />
        </label>
        <div
          className="user-chat-views"
          role="group"
          aria-label="Choose a view"
        >
          {(
            [
              ["web", "Browser"],
              ["mobile", "Mobile"],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              aria-pressed={view === value}
              onClick={() => go({ view: value })}
            >
              {label}
            </button>
          ))}
        </div>
        <ThemeSwitch />
        <button
          type="button"
          className={`user-chat-presence ${session.online ? "is-online" : ""}`}
          disabled={!connected || busy}
          onClick={() => void toggleOnline()}
          aria-label={`${session.online ? "Go offline" : "Go online"} as ${session.name}`}
        >
          <span className={`dot ${session.online ? "online" : ""}`} />
          <span className="presence-text">
            {session.online ? "Online" : "Offline"}
          </span>
        </button>
      </header>
      {error && (
        <p className="notice error user-chat-notice" role="alert">
          {error}
        </p>
      )}
      {qrCode && !qr && (
        <p className="notice user-chat-notice" role="status">
          This QR preview link is unavailable. It may have been deleted or the
          instance was reset.
        </p>
      )}
      <main className="user-chat-main">
        <ChatPhone
          // A new account or view starts a fresh chat state; drafts are kept per chat.
          key={`${waId}:${waba}:${view}:${qr?.code ?? ""}`}
          variant={view}
          session={session}
          state={state}
          connected={connected}
          scope={scope}
          announce
          historyVersion={`${model.snapshotVersion}`}
          prefill={
            initialPhone === qrPhone?.id ? qr?.prefilled_message : undefined
          }
          initialPhoneId={initialPhone}
          mediaToken={mediaToken}
          onPhoneChange={(phone) => go({ phone })}
        />
      </main>
    </Shell>
  );
}

function Shell({
  status,
  view,
  children,
}: {
  status: ConnectionStatus;
  view?: ChatView;
  children: ReactNode;
}) {
  return (
    <div
      className={`app workspace-app simulator-app user-chat-app${view ? ` is-${view}` : ""}`}
    >
      {status === "reconnecting" && (
        <p className="notice user-chat-notice" role="status">
          Connection lost. Reconnecting to Palomar…
        </p>
      )}
      {children}
    </div>
  );
}
