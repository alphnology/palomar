// Stable compatibility exports for fixtures; implementation is split by responsibility.
export type * from "./lib/protocol/types";
export { parseEvent } from "./lib/protocol/validators";
export { applyEvent, initialModel } from "./state/model";
export type { LiveModel } from "./state/model";
export { isDelivered } from "./lib/protocol/messages";
