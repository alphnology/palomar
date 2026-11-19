import { expect, it } from "vitest";
import { isAccountShortcut, type ShortcutKey } from "./accountShortcut";

const key = (value: string, extra: Partial<ShortcutKey> = {}): ShortcutKey => ({
  key: value,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  defaultPrevented: false,
  isComposing: false,
  ...extra,
});

it("jumps on / and on Ctrl+K or Cmd+K", () => {
  expect(isAccountShortcut(key("/"), false)).toBe(true);
  expect(isAccountShortcut(key("k", { ctrlKey: true }), false)).toBe(true);
  expect(isAccountShortcut(key("K", { metaKey: true }), false)).toBe(true);
});

it("leaves typing, other chords, and handled keys alone", () => {
  expect(isAccountShortcut(key("/"), true)).toBe(false);
  expect(isAccountShortcut(key("k", { ctrlKey: true }), true)).toBe(false);
  expect(isAccountShortcut(key("k"), false)).toBe(false);
  expect(isAccountShortcut(key("/", { ctrlKey: true }), false)).toBe(false);
  expect(
    isAccountShortcut(key("k", { ctrlKey: true, metaKey: true }), false),
  ).toBe(false);
  expect(
    isAccountShortcut(key("k", { ctrlKey: true, shiftKey: true }), false),
  ).toBe(false);
  expect(isAccountShortcut(key("/", { altKey: true }), false)).toBe(false);
  expect(isAccountShortcut(key("/", { isComposing: true }), false)).toBe(false);
  expect(isAccountShortcut(key("/", { defaultPrevented: true }), false)).toBe(
    false,
  );
});
