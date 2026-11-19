import { DEFAULT_WABA } from "../state/accounts";
import { WabaFinder } from "./WabaFinder";
import { LongSelect, LONG_SELECT_THRESHOLD } from "../components/ui/LongSelect";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Waba } from "../lib/protocol";
import type { ReactNode } from "react";
import { PortalNavigation } from "./PortalNavigation";
import type { Route } from "./router";
import { Link, useNavigation, portalHref } from "./router";
import { useLive } from "../state/LiveProvider";
import { Button } from "../components/ui/Primitives";
import { ThemeSwitch } from "../components/ui/ThemeSwitch";
import wordmarkDark from "../assets/palomar-wordmark-dark.svg";
import {
  ACCOUNT_SHORTCUT_HINT,
  ACCOUNT_SHORTCUT_KEYS,
  focusAccountSwitcher,
  isAccountShortcut,
  isTyping,
} from "./accountShortcut";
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
  // Group by business so each option shows only the WABA itself; WABAs whose business
  // is missing still need an option to stay selectable. One pass, redone only when
  // accounts change, since this renders on every live event.
  const groups = useMemo(() => {
    const owned = new Map<string, Waba[]>();
    const other: Waba[] = [];
    for (const waba of Object.values(data?.wabas ?? {})) {
      if (data?.businesses[waba.business_id]) {
        const list = owned.get(waba.business_id);
        if (list) list.push(waba);
        else owned.set(waba.business_id, [waba]);
      } else other.push(waba);
    }
    return [
      ...Object.values(data?.businesses ?? {}).map((business) => ({
        id: business.id,
        label: business.name,
        owned: owned.get(business.id) ?? [],
      })),
      { id: "", label: "Other", owned: other },
    ];
  }, [data?.wabas, data?.businesses]);
  const connected = status === "live";
  // "/" or Ctrl/Cmd+K jumps to the WABA switcher from anywhere in the portal,
  // except while typing or inside an open dialog.
  useEffect(() => {
    if (route.surface !== "portal") return;
    const jump = (event: KeyboardEvent) => {
      if (!isAccountShortcut(event, isTyping(event.target))) return;
      if (document.querySelector("dialog[open]")) return;
      if (focusAccountSwitcher()) event.preventDefault();
    };
    document.addEventListener("keydown", jump);
    return () => document.removeEventListener("keydown", jump);
  }, [route.surface]);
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
          <img className="on-light" src="/palomar-wordmark.svg" alt="Palomar" />
          <img className="on-dark" src={wordmarkDark} alt="Palomar" />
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
              {Object.keys(data?.wabas ?? {}).length > LONG_SELECT_THRESHOLD ? (
                // Hundreds of WABAs: one searchable field replaces the select and Find.
                <LongSelect
                  id="active-waba"
                  compactValue
                  value={active?.id ?? ""}
                  disabled={!data}
                  placeholder="Choose WABA"
                  onChange={(id) => navigate(portalHref(id, route.page))}
                  options={groups.flatMap(({ label, owned }) =>
                    owned.map((waba) => ({
                      value: waba.id,
                      label: `${waba.name} · ${waba.id.slice(-4)}`,
                      detail: label,
                    })),
                  )}
                />
              ) : (
                <>
                  <select
                    id="active-waba"
                    aria-keyshortcuts={ACCOUNT_SHORTCUT_KEYS}
                    title={ACCOUNT_SHORTCUT_HINT}
                    value={active?.id ?? ""}
                    disabled={!data}
                    onChange={(event) =>
                      navigate(portalHref(event.target.value, route.page))
                    }
                  >
                    <option value="" disabled>
                      Choose WABA
                    </option>
                    {groups.map(({ id, label, owned }) =>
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
              )}
              {data && (
                <span className="shortcut-hint" title={ACCOUNT_SHORTCUT_HINT}>
                  <kbd aria-hidden="true">/</kbd>
                  <span className="sr-only">{ACCOUNT_SHORTCUT_HINT}</span>
                </span>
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
        <ThemeSwitch />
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
              <div role="status" className="notice notice-action">
                <span>
                  Connection lost. Displayed data may be out of date;
                  reconnecting automatically.
                </span>
                {/* Backoff can reach 30 s; after restarting the server, skip the wait. */}
                <Button onClick={retry}>Retry now</Button>
              </div>
            )}
            {issue && (
              <div className="notice error notice-action" role="alert">
                <span>{issue}</span>
                {status === "incompatible" && (
                  <Button onClick={retry}>Retry live connection</Button>
                )}
              </div>
            )}
            {model.missedEvents > 0 &&
              dismissedRecovery !== model.recoveryVersion && (
                <div className="notice notice-action" role="status">
                  <span>
                    Some live updates arrived faster than the page could follow,
                    so it reloaded the current state. Nothing was lost.
                  </span>
                  <Button
                    aria-label="Dismiss recovery notice"
                    onClick={() => setDismissedRecovery(model.recoveryVersion)}
                  >
                    Dismiss
                  </Button>
                </div>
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
