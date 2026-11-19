import type { Snapshot } from "../protocol.ts";

export const snapshot: Snapshot = {
  data: {
    businesses: {
      "1000000000000000": { id: "1000000000000000", name: "Emulator Business" },
    },
    wabas: {
      "1000000000000101": {
        id: "1000000000000101",
        business_id: "1000000000000000",
        name: "Emulator Business",
        catalog_id: "1000000000000301",
      },
    },
    catalogs: {
      "1000000000000301": {
        id: "1000000000000301",
        business_id: "1000000000000000",
        name: "Emulator Catalog",
      },
    },
    app_id: "1000000000000001",
    waba_id: "1000000000000101",
    catalog_id: "1000000000000301",
    phone_numbers: {
      "1000000000000201": {
        id: "1000000000000201",
        waba_id: "1000000000000101",
        display_phone_number: "+1 555-010-0001",
        verified_name: "Emulator Business",
      },
    },
    blocked_users: { "1000000000000201": [] },
    qr_codes: {},
    templates: {},
    phone_settings: {
      "1000000000000201": {
        registration: "registered",
        verification: { status: "verified" },
        two_step_enabled: false,
        profile: {
          messaging_product: "whatsapp",
          about: "WhatsApp Cloud API, locally.",
          address: "",
          description: "",
          email: "",
          websites: [],
          vertical: "OTHER",
          profile_picture_url: "",
        },
        search_visibility: "VISIBLE",
        name_change: null,
        conversational_automation: {
          enable_welcome_message: false,
          prompts: [],
          commands: [],
        },
      },
    },
    media: {},
    messages: [],
    webhooks: [],
    subscriptions: {
      bindings: [],
      app_callback: null,
      fields: [],
      subscribed: false,
      waba_callback: null,
      phone_callbacks: {},
    },
    faults: [],
    sessions: {
      "15551230001": { wa_id: "15551230001", name: "Ana", online: true },
      "15551230002": { wa_id: "15551230002", name: "Ben", online: true },
    },
  },
  settings: {
    auth_mode: "lenient",
    sent_delay_ms: 100,
    delivered_delay_ms: 100,
    auto_read: false,
    auto_read_delay_ms: 1000,
    enforce_window: false,
    auto_create_sessions: true,
    auto_review_templates: true,
    template_review_delay_ms: 1000,
    webhook_timeout_ms: 3000,
    webhook_max_attempts: 3,
    webhook_retry_delay_ms: 500,
  },
  requests: [],
};

/** The base snapshot plus `count` businesses, WABAs, registered numbers, and users. */
export function scaledSnapshot(count: number): Snapshot {
  const data = structuredClone(snapshot.data);
  const settings = data.phone_settings["1000000000000201"]!;
  for (let i = 1; i <= count; i += 1) {
    const n = String(i).padStart(3, "0");
    const business = `2000000000000${n}`;
    const waba = `2000000000001${n}`;
    const phone = `2000000000002${n}`;
    data.businesses[business] = { id: business, name: `Seed Business ${n}` };
    data.wabas[waba] = {
      id: waba,
      business_id: business,
      name: `Seed WABA ${n}`,
      catalog_id: null,
    };
    data.phone_numbers[phone] = {
      id: phone,
      waba_id: waba,
      display_phone_number: `+1555020${String(i).padStart(4, "0")}`,
      verified_name: `Seed WABA ${n}`,
    };
    data.blocked_users[phone] = [];
    data.phone_settings[phone] = structuredClone(settings);
    const user = `1555123${String(i + 100).padStart(4, "0")}`;
    data.sessions[user] = { wa_id: user, name: `User ${n}`, online: true };
  }
  return { ...snapshot, data };
}
