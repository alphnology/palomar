/** `aria-keyshortcuts` for the active-WABA switcher. */
export const ACCOUNT_SHORTCUT_KEYS = "/ Control+K Meta+K";
export const ACCOUNT_SHORTCUT_HINT =
  "Press / or Ctrl+K (⌘K on a Mac) to switch WABA";

// Inputs that do not take typed text, so a "/" there is not part of any text.
const NON_TEXT_INPUTS = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "image",
  "radio",
  "range",
  "reset",
  "submit",
]);

/** True while focus is somewhere the user types: text fields, selects, editable content. */
export function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target instanceof HTMLInputElement)
    return !NON_TEXT_INPUTS.has(target.type);
  if (
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement
  )
    return true;
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || !!target.closest("[contenteditable]"))
  );
}

export interface ShortcutKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  defaultPrevented: boolean;
  isComposing: boolean;
}

/** "/" alone, or Ctrl+K / Cmd+K, pressed while not typing. */
export function isAccountShortcut(
  event: ShortcutKey,
  typing: boolean,
): boolean {
  if (typing || event.defaultPrevented || event.isComposing || event.altKey)
    return false;
  if (event.key === "/") return !event.ctrlKey && !event.metaKey;
  return (
    event.key.toLowerCase() === "k" &&
    event.ctrlKey !== event.metaKey &&
    !event.shiftKey
  );
}

/**
 * Moves focus to the quickest way to switch WABA: the search of the "Find"
 * panel when there is one, otherwise the switcher itself (a searchable one
 * opens its list on focus).
 */
export function focusAccountSwitcher(root: ParentNode = document): boolean {
  const finder = root.querySelector<HTMLDetailsElement>(".waba-finder");
  if (finder) {
    // Opening it focuses its search box (see WabaFinder's toggle handler).
    if (finder.open) finder.querySelector("input")?.focus();
    else finder.open = true;
    return true;
  }
  const switcher = root.querySelector<HTMLElement>("#active-waba");
  if (!switcher || (switcher as HTMLInputElement).disabled) return false;
  // Focus only: opening a native picker would move focus into its options.
  switcher.focus();
  return true;
}
