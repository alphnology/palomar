import type { MessageStatus } from "./types";

/** The message reached the user's device, including later read/play receipts. */
export function isDelivered(status: MessageStatus): boolean {
  return status === "delivered" || status === "read" || status === "played";
}
