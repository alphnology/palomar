// Account views are derived from authoritative ownership, never used as authorization.
import type { Snapshot, Webhook } from "../lib/protocol";
import type { LiveModel } from "./model";
export const DEFAULT_WABA = "1000000000000101";
export function webhookWaba(webhook: Webhook): string | undefined {
  if (webhook.waba_id) return webhook.waba_id;
  try {
    const value: unknown = JSON.parse(webhook.body);
    if (
      typeof value !== "object" ||
      value === null ||
      !("entry" in value) ||
      !Array.isArray(value.entry)
    )
      return;
    const entry: unknown = value.entry[0];
    if (
      typeof entry === "object" &&
      entry !== null &&
      "id" in entry &&
      typeof entry.id === "string"
    )
      return entry.id;
  } catch {
    /* Invalid captures remain visible in the instance journal. */
  }
}
export function accountSnapshot(
  snapshot: Snapshot | null,
  id: string,
): Snapshot | null {
  if (!snapshot || !snapshot.data.wabas[id]) return null;
  const data = snapshot.data;
  const phones = Object.fromEntries(
    Object.entries(data.phone_numbers).filter(
      ([, phone]) => phone.waba_id === id,
    ),
  );
  const owns = (phone: string) => !!phones[phone];
  const binding = data.subscriptions.bindings.find(
    (binding) => binding.waba_id === id && binding.app_id === data.app_id,
  );
  return {
    ...snapshot,
    data: {
      ...data,
      waba_id: id,
      catalog_id: data.wabas[id]!.catalog_id ?? "",
      phone_numbers: phones,
      phone_settings: Object.fromEntries(
        Object.entries(data.phone_settings).filter(([phone]) => owns(phone)),
      ),
      blocked_users: Object.fromEntries(
        Object.entries(data.blocked_users).filter(([phone]) => owns(phone)),
      ),
      templates: Object.fromEntries(
        Object.entries(data.templates).filter(
          ([, template]) => template.waba_id === id,
        ),
      ),
      flows: Object.fromEntries(
        Object.entries(data.flows ?? {}).filter(
          ([, flow]) => flow.waba_id === id,
        ),
      ),
      media: Object.fromEntries(
        Object.entries(data.media).filter(([, media]) =>
          owns(media.phone_number_id),
        ),
      ),
      qr_codes: Object.fromEntries(
        Object.entries(data.qr_codes).filter(([, qr]) =>
          owns(qr.phone_number_id),
        ),
      ),
      typing: data.typing?.filter((entry) => owns(entry.phone_number_id)),
      messages: data.messages.filter((message) =>
        owns(message.phone_number_id),
      ),
      webhooks: data.webhooks.filter((hook) => webhookWaba(hook) === id),
      faults: data.faults.filter((fault) => fault.waba_id === id),
      subscriptions: {
        ...data.subscriptions,
        subscribed: binding?.subscribed ?? false,
        waba_callback: binding?.callback ?? null,
        phone_callbacks: Object.fromEntries(
          Object.entries(data.subscriptions.phone_callbacks).filter(([phone]) =>
            owns(phone),
          ),
        ),
        bindings: data.subscriptions.bindings.filter(
          (binding) => binding.waba_id === id,
        ),
      },
    },
  };
}
export function accountModel(model: LiveModel, id: string): LiveModel {
  return {
    ...model,
    snapshot: accountSnapshot(model.snapshot, id),
    requests: model.requests.filter((request) => request.waba_id === id),
  };
}
