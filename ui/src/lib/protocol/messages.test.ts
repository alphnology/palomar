import { expect, it } from "vitest";
import { isDelivered } from "./messages";
import type { MessageStatus } from "./types";

it.each<[MessageStatus, boolean]>([
  ["accepted", false],
  ["sent", false],
  ["delivered", true],
  ["read", true],
  ["played", true],
  ["failed", false],
])("device delivery for %s is %s", (status, expected) => {
  expect(isDelivered(status)).toBe(expected);
});
