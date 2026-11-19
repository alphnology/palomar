// The viewer's light, dark or system theme. It is a per-browser convenience, so it lives
// in localStorage (guarded: storage can be missing or blocked) and never reaches the server.
// index.html applies the stored choice before the first paint; this module keeps it in
// step afterwards, including when the system theme changes under "system".
import { useSyncExternalStore } from "react";

export type ThemeChoice = "system" | "light" | "dark";
export type Theme = "light" | "dark";

/** Shared with the pre-paint script in index.html. */
export const THEME_KEY = "palomar-theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

export function parseThemeChoice(value: unknown): ThemeChoice {
  return value === "light" || value === "dark" ? value : "system";
}

export function resolveTheme(choice: ThemeChoice, systemDark: boolean): Theme {
  if (choice === "system") return systemDark ? "dark" : "light";
  return choice;
}

function readChoice(): ThemeChoice {
  try {
    return parseThemeChoice(window.localStorage.getItem(THEME_KEY));
  } catch {
    return "system";
  }
}

function systemDark() {
  return typeof window.matchMedia === "function"
    ? window.matchMedia(DARK_QUERY).matches
    : false;
}

let choice: ThemeChoice =
  typeof window === "undefined" ? "system" : readChoice();
const listeners = new Set<() => void>();

function apply() {
  document.documentElement.dataset.theme = resolveTheme(choice, systemDark());
}

export function setThemeChoice(next: ThemeChoice) {
  choice = next;
  try {
    if (next === "system") window.localStorage.removeItem(THEME_KEY);
    else window.localStorage.setItem(THEME_KEY, next);
  } catch {
    // Storage is blocked: the choice still holds for this page.
  }
  apply();
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  const query =
    typeof window.matchMedia === "function"
      ? window.matchMedia(DARK_QUERY)
      : undefined;
  // Another tab changed the choice, or the system theme flipped under "system".
  const sync = () => {
    choice = readChoice();
    apply();
    listener();
  };
  const onStorage = (event: StorageEvent) => {
    if (event.key === THEME_KEY || event.key === null) sync();
  };
  query?.addEventListener("change", sync);
  window.addEventListener("storage", onStorage);
  return () => {
    listeners.delete(listener);
    query?.removeEventListener("change", sync);
    window.removeEventListener("storage", onStorage);
  };
}

export function useThemeChoice() {
  return useSyncExternalStore(
    subscribe,
    () => choice,
    () => "system" as const,
  );
}
