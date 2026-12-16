import type { Message, MessageStatus } from "./types";

/** The message reached the user's device, including later read/play receipts. */
export function isDelivered(status: MessageStatus): boolean {
  return status === "delivered" || status === "read" || status === "played";
}

/** The Flow a Flow message or a template's FLOW button opens. */
export function messageFlow(message: Message) {
  return message.flow ?? message.template?.flow;
}
