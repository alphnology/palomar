import { isDelivered } from "../lib/protocol/messages";
import type {
  Message,
  RequestLog,
  Snapshot,
  LiveEvent,
} from "../lib/protocol/types";
const CALL_CAPACITY = 100;
export interface LiveModel {
  snapshot: Snapshot | null;
  requests: RequestLog[];
  lastEvent: number;
  missedEvents: number;
  resetVersion: number;
  recoveryVersion: number;
  snapshotVersion: number;
}
export const MESSAGE_CAPACITY = 1024;
// Mirrors server eviction, including targets pinned by pending or incoming reactions.
export function appendMessage(
  messages: Message[],
  message: Message,
): Message[] {
  if (messages.length < MESSAGE_CAPACITY) return [...messages, message];
  const target = (entry: Message) =>
    entry.rich?.type === "reaction" ? entry.rich.data.message_id : undefined;
  const protectedTargets = new Set(
    messages
      .filter((entry) => ["accepted", "sent"].includes(entry.status))
      .map(target),
  );
  protectedTargets.add(target(message));
  const settled = messages.findIndex(
    (retained) =>
      (isDelivered(retained.status) || retained.status === "failed") &&
      !protectedTargets.has(retained.id),
  );
  const index = settled === -1 ? 0 : settled;
  return [...messages.slice(0, index), ...messages.slice(index + 1), message];
}
export const initialModel: LiveModel = {
  snapshot: null,
  requests: [],
  lastEvent: -1,
  missedEvents: 0,
  resetVersion: 0,
  recoveryVersion: 0,
  snapshotVersion: 0,
};

export function applyEvent(model: LiveModel, event: LiveEvent): LiveModel {
  // Snapshots are authoritative, including after a server restart resets its sequence.
  if (event.type === "snapshot")
    return {
      snapshotVersion: model.snapshotVersion + 1,
      resetVersion:
        model.resetVersion +
        (model.snapshot && event.id < model.lastEvent ? 1 : 0),
      recoveryVersion:
        model.recoveryVersion + (event.data.missed_events > 0 ? 1 : 0),
      snapshot: event.data.state,
      requests: event.data.state.requests.slice(-256),
      lastEvent: event.id,
      missedEvents: event.data.missed_events,
    };
  if (event.id <= model.lastEvent) return model;
  if (event.type === "state_reset")
    return {
      ...model,
      resetVersion: model.resetVersion + 1,
      snapshotVersion: model.snapshotVersion + 1,
      snapshot: event.data,
      requests: event.data.requests.slice(-256),
      lastEvent: event.id,
    };
  if (event.type === "request_recorded")
    return {
      ...model,
      requests: [...model.requests, event.data].slice(-256),
      lastEvent: event.id,
    };
  if (!model.snapshot) return { ...model, lastEvent: event.id };
  const data = model.snapshot.data;
  if (event.type === "flow_changed" || event.type === "flow_deleted") {
    const flows = { ...data.flows };
    if (event.type === "flow_changed") flows[event.data.id] = event.data;
    else delete flows[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, flows } },
    };
  }
  if (event.type === "blocklist_changed")
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          blocked_users: {
            ...data.blocked_users,
            [event.data.phone_number_id]: event.data.users,
          },
        },
      },
    };
  if (event.type === "template_changed" || event.type === "template_deleted") {
    const templates = { ...data.templates };
    if (event.type === "template_changed")
      templates[event.data.id] = event.data;
    else delete templates[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, templates } },
    };
  }
  if (event.type === "qr_changed" || event.type === "qr_deleted") {
    const qr_codes = { ...data.qr_codes };
    if (event.type === "qr_changed") qr_codes[event.data.code] = event.data;
    else delete qr_codes[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, qr_codes } },
    };
  }
  if (event.type === "phone_created") {
    const { phone, settings } = event.data;
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          phone_numbers: { ...data.phone_numbers, [phone.id]: phone },
          phone_settings: { ...data.phone_settings, [phone.id]: settings },
          blocked_users: { ...data.blocked_users, [phone.id]: [] },
        },
      },
    };
  }
  if (event.type === "phone_number_changed") {
    const phone = event.data;
    if (!data.phone_numbers[phone.id]) return { ...model, lastEvent: event.id };
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          phone_numbers: { ...data.phone_numbers, [phone.id]: phone },
        },
      },
    };
  }
  if (event.type === "phone_changed") {
    const { phone_number_id, ...phone } = event.data;
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          phone_settings: { ...data.phone_settings, [phone_number_id]: phone },
        },
      },
    };
  }
  if (event.type === "media_stored" || event.type === "media_deleted") {
    const media = { ...data.media };
    if (event.type === "media_stored") media[event.data.id] = event.data;
    else delete media[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, media } },
    };
  }
  if (event.type === "call_changed") {
    const calls = (data.calls ?? []).filter(
      (call) => call.id !== event.data.id,
    );
    calls.push(event.data);
    // Mirrors `RETAINED_CALLS` in `src/calls.rs`: the oldest ended calls go first.
    while (calls.length > CALL_CAPACITY) {
      const ended = calls.findIndex((call) => call.state === "ended");
      if (ended < 0) break;
      calls.splice(ended, 1);
    }
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, calls } },
    };
  }
  if (event.type === "typing_changed") {
    const typing = (data.typing ?? []).filter(
      (entry) =>
        entry.phone_number_id !== event.data.phone_number_id ||
        entry.wa_id !== event.data.wa_id,
    );
    if (event.data.active)
      typing.push({
        phone_number_id: event.data.phone_number_id,
        wa_id: event.data.wa_id,
      });
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, typing } },
    };
  }
  if (event.type === "message_changed") {
    const found = data.messages.some((message) => message.id === event.data.id);
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          messages: found
            ? data.messages.map((message) =>
                message.id === event.data.id ? event.data : message,
              )
            : appendMessage(data.messages, event.data),
        },
      },
    };
  }
  if (event.type === "business_changed" || event.type === "business_deleted") {
    const businesses = { ...data.businesses };
    if (event.type === "business_changed")
      businesses[event.data.id] = event.data;
    else delete businesses[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, businesses } },
    };
  }
  if (event.type === "waba_changed" || event.type === "waba_deleted") {
    const wabas = { ...data.wabas };
    if (event.type === "waba_changed") wabas[event.data.id] = event.data;
    else delete wabas[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, wabas } },
    };
  }
  if (event.type === "settings_changed")
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, settings: event.data },
    };
  if (event.type === "session_deleted") {
    const sessions = { ...data.sessions };
    delete sessions[event.data];
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, sessions } },
    };
  }
  if (event.type === "session_changed")
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: {
          ...data,
          sessions: { ...data.sessions, [event.data.wa_id]: event.data },
        },
      },
    };
  if (event.type === "subscriptions_changed")
    return {
      ...model,
      lastEvent: event.id,
      snapshot: {
        ...model.snapshot,
        data: { ...data, subscriptions: event.data },
      },
    };
  if (event.type === "faults_changed")
    return {
      ...model,
      lastEvent: event.id,
      snapshot: { ...model.snapshot, data: { ...data, faults: event.data } },
    };
  const found = data.webhooks.some((webhook) => webhook.id === event.data.id);
  return {
    ...model,
    lastEvent: event.id,
    snapshot: {
      ...model.snapshot,
      data: {
        ...data,
        webhooks: found
          ? data.webhooks.map((webhook) =>
              webhook.id === event.data.id ? event.data : webhook,
            )
          : [...data.webhooks, event.data].slice(-256),
      },
    },
  };
}
