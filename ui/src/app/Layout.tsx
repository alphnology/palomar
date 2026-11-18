import { DEFAULT_WABA } from "../state/accounts";
import { WabaFinder } from "./WabaFinder";
import { useRef, useState } from "react";
import type { ReactNode } from "react";
import { PortalNavigation } from "./PortalNavigation";
import type { Route } from "./router";
import { Link, useNavigation, portalHref } from "./router";
import { useLive } from "../state/LiveProvider";
export function Layout({
  route,
  children,
}: {
  route: Route;
  children: ReactNode;
}) {
  const navigate = useNavigation();
  const [dismissedRecovery, setDismissedRecovery] = useState(-1);
  const [menuOpen, setMenuOpen] = useState(false);
  const main = useRef<HTMLElement>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  function closeMenu() {
    setMenuOpen(false);
    if (menuOpen) main.current?.focus();
  }
  const { model, status, issue, retry } = useLive();
  const data = model.snapshot?.data;
  const active = data?.wabas[route.waba];
  const connected = status === "live";
  return (
    <div
      onKeyDown={(event) => {
        if (event.key === "Escape" && menuOpen) {
          setMenuOpen(false);
          menuButton.current?.focus();
        }
      }}
      className={`app workspace-app ${route.surface === "simulator" ? "simulator-app" : "portal-app"}`}
    >
      <a className="skip-navigation" href="#workspace-content">
        Skip to content
      </a>
      <header className="topbar">
        {route.surface === "portal" && (
          <button
            ref={menuButton}
            className="portal-menu-toggle"
            aria-controls="portal-navigation"
            aria-expanded={menuOpen}
            onClick={() => setMenuOpen(!menuOpen)}
          >
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.8"
              aria-hidden="true"
            >
              <path
                d={
                  menuOpen
                    ? "M6 6l12 12 M6 18L18 6"
                    : "M4 6h16 M4 12h16 M4 18h16"
                }
              />
            </svg>
            Menu
          </button>
        )}
        <Link className="brand" href="/portal">
          <img src="/palomar-wordmark.svg" alt="Palomar" />
        </Link>
        <div className="account-context">
          {route.surface === "portal" ? (
            <>
              <span>
                {active
                  ? data?.businesses[active.business_id]?.name
                  : "Local instance"}
              </span>
              <span aria-hidden="true">/</span>
              <label className="sr-only" htmlFor="active-waba">
                Active WABA
              </label>
              <select
                id="active-waba"
                value={active?.id ?? ""}
                disabled={!data}
                onChange={(event) =>
                  navigate(portalHref(event.target.value, route.page))
                }
              >
                <option value="" disabled>
                  Choose WABA
                </option>
                {/* Group by business so each option shows only the WABA itself; WABAs
                    whose business is missing still need an option to stay selectable. */}
                {[
                  ...Object.values(data?.businesses ?? {}).map((business) => ({
                    id: business.id,
                    label: business.name,
                    owned: Object.values(data?.wabas ?? {}).filter(
                      (waba) => waba.business_id === business.id,
                    ),
                  })),
                  {
                    id: "",
                    label: "Other",
                    owned: Object.values(data?.wabas ?? {}).filter(
                      (waba) => !data?.businesses[waba.business_id],
                    ),
                  },
                ].map(({ id, label, owned }) =>
                  owned.length === 0 ? null : (
                    <optgroup key={id} label={label}>
                      {owned.map((waba) => (
                        <option key={waba.id} value={waba.id}>
                          {waba.name} · {waba.id.slice(-4)}
                        </option>
                      ))}
                    </optgroup>
                  ),
                )}
              </select>
              {data && route.page && (
                <WabaFinder data={data} page={route.page} />
              )}
            </>
          ) : (
            <strong>User simulator</strong>
          )}
        </div>
        <div className="connection" role="status">
          <span className={`dot ${connected ? "online" : ""}`} />
          {connected
            ? "Emulator connected"
            : status === "incompatible"
              ? "Incompatible server"
              : status === "reconnecting"
                ? "Reconnecting…"
                : "Connecting…"}
        </div>
        <Link
          className="secondary surface-link"
          href={
            route.surface === "portal"
              ? `/simulator${route.waba === DEFAULT_WABA ? "" : `?waba=${encodeURIComponent(route.waba)}`}`
              : portalHref(route.waba, "overview")
          }
        >
          {route.surface === "portal" ? "User simulator" : "Developer portal"}
        </Link>
      </header>
      <div className="workspace-body">
        {route.surface === "portal" && (
          <PortalNavigation
            route={route}
            open={menuOpen}
            onNavigate={closeMenu}
          />
        )}
        <div className="workspace-content">
          <main id="workspace-content" ref={main} tabIndex={-1}>
            {status === "reconnecting" && (
              <p role="status" className="notice">
                Connection lost. Displayed data may be out of date; reconnecting
                automatically.
                {/* Backoff can reach 30 s; after restarting the server, skip the wait. */}
                <button className="secondary" onClick={retry}>
                  Retry now
                </button>
              </p>
            )}
            {issue && (
              <p className="notice error" role="alert">
                {issue}
                {status === "incompatible" && (
                  <button className="secondary" onClick={retry}>
                    Retry live connection
                  </button>
                )}
              </p>
            )}
            {model.missedEvents > 0 &&
              dismissedRecovery !== model.recoveryVersion && (
                <p className="notice" role="status">
                  Live history fell behind; restored a current snapshot.
                  <button
                    className="secondary"
                    onClick={() => setDismissedRecovery(model.recoveryVersion)}
                  >
                    Dismiss recovery notice
                  </button>
                </p>
              )}
            {children}
          </main>
        </div>
      </div>
      <footer>
        <span>WhatsApp Cloud API, locally.</span>
        <span>Palomar · local emulator</span>
      </footer>
    </div>
  );
}
