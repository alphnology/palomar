import { isInteractive, isInteractiveReply } from "./interactive";
import { isSentFlow } from "./flows";
import type {
  Call,
  Business,
  Flow,
  Waba,
  PhoneNumber,
  TemplateComponent,
  Template,
  QrCode,
  PhoneSettings,
  Media,
  Session,
  RequestLog,
  RenderedTemplate,
  SentMedia,
  RichContent,
  Message,
  SubscriptionView,
  Fault,
  FiredFault,
  Attempt,
  Webhook,
  Snapshot,
  LiveEvent,
} from "./types";
function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function integer(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}
function flow(value: unknown): value is Flow {
  return (
    record(value) &&
    integer(value.updated_at) &&
    typeof value.id === "string" &&
    typeof value.waba_id === "string" &&
    typeof value.name === "string" &&
    ["DRAFT", "PUBLISHED", "DEPRECATED"].includes(String(value.status)) &&
    Array.isArray(value.categories) &&
    value.categories.every((entry) => typeof entry === "string") &&
    (value.endpoint_uri === undefined ||
      typeof value.endpoint_uri === "string") &&
    (value.asset_bytes === null || integer(value.asset_bytes)) &&
    integer(value.asset_revision) &&
    Array.isArray(value.validation_errors) &&
    value.validation_errors.every(
      (error) =>
        record(error) &&
        typeof error.error === "string" &&
        typeof error.error_type === "string" &&
        typeof error.message === "string" &&
        (error.pointers === undefined ||
          (Array.isArray(error.pointers) &&
            error.pointers.every(
              (p) => record(p) && typeof p.path === "string",
            ))) &&
        ["line_start", "line_end", "column_start", "column_end"].every((key) =>
          integer(error[key]),
        ),
    )
  );
}
function request(value: unknown): value is RequestLog {
  return (
    record(value) &&
    (value.timestamp === undefined || typeof value.timestamp === "string") &&
    (value.edge === undefined || typeof value.edge === "string") &&
    typeof value.id === "string" &&
    typeof value.method === "string" &&
    typeof value.route === "string" &&
    integer(value.status) &&
    value.status >= 100 &&
    value.status <= 599 &&
    (value.error === undefined ||
      (record(value.error) &&
        integer(value.error.code) &&
        typeof value.error.message === "string" &&
        typeof value.error.details === "string")) &&
    (value.fault === undefined || firedFault(value.fault))
  );
}
function firedFault(value: unknown): value is FiredFault {
  return (
    record(value) &&
    (value.waba_id === null || typeof value.waba_id === "string") &&
    typeof value.id === "string" &&
    FAULT_MESSAGE_TYPES.includes(String(value.message_type)) &&
    (value.recipient === null || typeof value.recipient === "string")
  );
}
function strings(value: unknown): value is string[] {
  return (
    Array.isArray(value) && value.every((text) => typeof text === "string")
  );
}
function namedExamples(value: unknown): boolean {
  return (
    Array.isArray(value) &&
    value.every(
      (example) =>
        record(example) &&
        typeof example.param_name === "string" &&
        typeof example.example === "string",
    )
  );
}
function bookingUrl(value: unknown): boolean {
  return (
    record(value) &&
    typeof value.url === "string" &&
    (value.example === undefined || strings(value.example))
  );
}
function templateButton(value: unknown): boolean {
  if (!record(value)) return false;
  if (value.type === "BOOKING_STATUS")
    return (
      (value.booking_url === undefined || bookingUrl(value.booking_url)) &&
      (value.booking_management_url === undefined ||
        bookingUrl(value.booking_management_url)) &&
      (value.notes === undefined ||
        (record(value.notes) && typeof value.notes.text === "string"))
    );
  if (value.type === "COPY_CODE") return typeof value.example === "string";
  if (value.type === "REQUEST_CONTACT_INFO") return true;
  if (["CATALOG", "MPM", "SPM"].includes(String(value.type)))
    return typeof value.text === "string";
  if (value.type === "VOICE_CALL")
    return (
      (value.text === undefined || typeof value.text === "string") &&
      (value.ttl_minutes === undefined || integer(value.ttl_minutes))
    );
  if (value.type === "FLOW")
    return (
      typeof value.text === "string" &&
      typeof value.flow_id === "string" &&
      (value.flow_action === undefined ||
        ["navigate", "data_exchange"].includes(String(value.flow_action))) &&
      (value.navigate_screen === undefined ||
        typeof value.navigate_screen === "string")
    );
  if (typeof value.text !== "string") return false;
  if (value.type === "QUICK_REPLY") return true;
  if (value.type === "PHONE_NUMBER")
    return typeof value.phone_number === "string";
  return (
    value.type === "URL" &&
    typeof value.url === "string" &&
    (value.example === undefined || strings(value.example))
  );
}
function templateComponent(value: unknown): value is TemplateComponent {
  if (record(value) && value.type === "BUTTONS")
    return (
      Array.isArray(value.buttons) &&
      value.buttons.length <= 10 &&
      value.buttons.every(templateButton)
    );
  if (record(value) && value.type === "HEADER")
    return (
      ["TEXT", "IMAGE", "VIDEO", "DOCUMENT", "LOCATION", "PRODUCT"].includes(
        String(value.format),
      ) &&
      (value.format === "TEXT"
        ? typeof value.text === "string"
        : value.text === undefined) &&
      (value.example === undefined ||
        (record(value.example) &&
          (value.example.header_text === undefined ||
            strings(value.example.header_text)) &&
          (value.example.header_handle === undefined ||
            strings(value.example.header_handle)) &&
          (value.example.header_text_named_params === undefined ||
            namedExamples(value.example.header_text_named_params))))
    );
  if (record(value) && value.type === "call_permission_request") return true;
  if (record(value) && value.type === "CAROUSEL")
    return (
      Array.isArray(value.cards) &&
      value.cards.length <= 10 &&
      value.cards.every(
        (card) =>
          record(card) &&
          Array.isArray(card.components) &&
          card.components.every(
            (component) =>
              record(component) &&
              component.type !== "CAROUSEL" &&
              templateComponent(component),
          ),
      )
    );
  if (record(value) && value.type === "limited_time_offer")
    return (
      record(value.limited_time_offer) &&
      typeof value.limited_time_offer.text === "string" &&
      (value.limited_time_offer.has_expiration === undefined ||
        typeof value.limited_time_offer.has_expiration === "boolean")
    );
  if (!record(value) || typeof value.text !== "string") return false;
  if (value.type === "FOOTER") return true;
  return (
    value.type === "BODY" &&
    (value.example === undefined ||
      (record(value.example) &&
        (value.example.body_text === undefined ||
          (Array.isArray(value.example.body_text) &&
            value.example.body_text.every(strings))) &&
        (value.example.body_text_named_params === undefined ||
          namedExamples(value.example.body_text_named_params))))
  );
}
function template(value: unknown): value is Template {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.waba_id === "string" &&
    typeof value.name === "string" &&
    typeof value.language === "string" &&
    ["MARKETING", "UTILITY", "AUTHENTICATION"].includes(
      String(value.category),
    ) &&
    // Only authentication templates carry their options, as the server stores them.
    (value.category === "AUTHENTICATION"
      ? authentication(value.authentication)
      : value.authentication === undefined) &&
    ["POSITIONAL", "NAMED"].includes(String(value.parameter_format)) &&
    [
      "PENDING",
      "APPROVED",
      "REJECTED",
      "PAUSED",
      "DISABLED",
      "ARCHIVED",
    ].includes(String(value.status)) &&
    Array.isArray(value.components) &&
    value.components.every(templateComponent) &&
    (value.rejected_reason === null ||
      typeof value.rejected_reason === "string") &&
    (value.message_send_ttl_seconds === undefined ||
      Number.isInteger(value.message_send_ttl_seconds))
  );
}
function qr(value: unknown): value is QrCode {
  return (
    record(value) &&
    typeof value.code === "string" &&
    typeof value.phone_number_id === "string" &&
    typeof value.prefilled_message === "string" &&
    typeof value.deep_link_url === "string"
  );
}
function automation(value: unknown): boolean {
  return (
    record(value) &&
    typeof value.enable_welcome_message === "boolean" &&
    Array.isArray(value.prompts) &&
    value.prompts.every((prompt) => typeof prompt === "string") &&
    Array.isArray(value.commands) &&
    value.commands.every(
      (command) =>
        record(command) &&
        typeof command.command_name === "string" &&
        typeof command.command_description === "string",
    )
  );
}
function phoneSettings(value: unknown): value is PhoneSettings {
  if (!record(value) || !record(value.verification) || !record(value.profile))
    return false;
  const profile = value.profile;
  const verification = value.verification;
  return (
    ["registered", "deregistered"].includes(String(value.registration)) &&
    typeof value.two_step_enabled === "boolean" &&
    ["VISIBLE", "HIDDEN"].includes(String(value.search_visibility)) &&
    (value.name_change === null ||
      (record(value.name_change) &&
        typeof value.name_change.display_name === "string" &&
        ["PENDING_REVIEW", "APPROVED", "DECLINED"].includes(
          String(value.name_change.status),
        ))) &&
    (verification.status === "verified" ||
      verification.status === "unverified" ||
      (verification.status === "code_requested" &&
        integer(verification.expires_at))) &&
    profile.messaging_product === "whatsapp" &&
    [
      "about",
      "address",
      "description",
      "email",
      "vertical",
      "profile_picture_url",
    ].every((key) => typeof profile[key] === "string") &&
    Array.isArray(profile.websites) &&
    profile.websites.every((url) => typeof url === "string") &&
    automation(value.conversational_automation)
  );
}
function media(value: unknown): value is Media {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.phone_number_id === "string" &&
    typeof value.filename === "string" &&
    typeof value.mime_type === "string" &&
    typeof value.sha256 === "string" &&
    /^[a-f0-9]{64}$/.test(value.sha256) &&
    integer(value.file_size) &&
    typeof value.created_at === "string" &&
    (value.expires_at === undefined || integer(value.expires_at)) &&
    (value.use_case === undefined ||
      value.use_case === "call_voicemail_announcement")
  );
}
const CALL_STATES = ["ringing", "pre_accepted", "ongoing", "ended"];
const CALL_END_REASONS = [
  "business_rejected",
  "business_terminated",
  "user_hung_up",
  "user_declined",
  "not_answered",
];
function optionalInteger(value: unknown): boolean {
  return value === undefined || integer(value);
}
function call(value: unknown): value is Call {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.phone_number_id === "string" &&
    typeof value.wa_id === "string" &&
    (value.direction === "USER_INITIATED" ||
      value.direction === "BUSINESS_INITIATED") &&
    CALL_STATES.includes(String(value.state)) &&
    integer(value.created_at) &&
    optionalInteger(value.start_time) &&
    optionalInteger(value.end_time) &&
    (value.end_reason === undefined ||
      CALL_END_REASONS.includes(String(value.end_reason))) &&
    (value.answer_sdp === undefined || typeof value.answer_sdp === "string") &&
    (value.biz_opaque_callback_data === undefined ||
      typeof value.biz_opaque_callback_data === "string") &&
    (value.cta_payload === undefined || typeof value.cta_payload === "string")
  );
}
function session(value: unknown): value is Session {
  return (
    record(value) &&
    typeof value.wa_id === "string" &&
    typeof value.name === "string" &&
    typeof value.online === "boolean"
  );
}
function renderedTemplate(value: unknown): value is RenderedTemplate {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    typeof value.language === "string" &&
    ["MARKETING", "UTILITY", "AUTHENTICATION"].includes(
      String(value.category),
    ) &&
    (value.header === null || typeof value.header === "string") &&
    (value.footer === null || typeof value.footer === "string") &&
    (value.header_attachment === undefined ||
      headerAttachment(value.header_attachment)) &&
    (value.buttons === undefined ||
      (Array.isArray(value.buttons) &&
        value.buttons.length <= 10 &&
        value.buttons.every(renderedButton))) &&
    (value.limited_time_offer === undefined ||
      (record(value.limited_time_offer) &&
        typeof value.limited_time_offer.text === "string" &&
        (value.limited_time_offer.has_expiration === undefined ||
          typeof value.limited_time_offer.has_expiration === "boolean") &&
        integer(value.limited_time_offer.expiration_time_ms))) &&
    (value.tap_target_configuration === undefined ||
      (Array.isArray(value.tap_target_configuration) &&
        value.tap_target_configuration.every(
          (target) =>
            record(target) &&
            typeof target.url === "string" &&
            typeof target.title === "string",
        ))) &&
    (value.call_permission_request === undefined ||
      typeof value.call_permission_request === "boolean") &&
    (value.flow === undefined || isSentFlow(value.flow)) &&
    (value.carousel === undefined ||
      (Array.isArray(value.carousel) &&
        value.carousel.length <= 10 &&
        value.carousel.every(renderedCard)))
  );
}
function renderedCard(value: unknown): boolean {
  return (
    record(value) &&
    integer(value.card_index) &&
    headerAttachment(value.header) &&
    (value.body === undefined || typeof value.body === "string") &&
    (value.buttons === undefined ||
      (Array.isArray(value.buttons) &&
        value.buttons.length <= 2 &&
        value.buttons.every(renderedButton)))
  );
}
function productSections(value: unknown): boolean {
  return (
    Array.isArray(value) &&
    value.every(
      (section) =>
        record(section) &&
        (section.title === undefined || typeof section.title === "string") &&
        Array.isArray(section.product_items) &&
        section.product_items.every(
          (item) =>
            record(item) && typeof item.product_retailer_id === "string",
        ),
    )
  );
}
function headerAttachment(value: unknown): boolean {
  if (!record(value)) return false;
  if (value.type === "media") return sentMedia(value.media);
  if (value.type === "location")
    return rich({ type: "location", data: value.location });
  if (value.type === "product")
    return (
      record(value.product) &&
      typeof value.product.product_retailer_id === "string" &&
      typeof value.product.catalog_id === "string"
    );
  return (
    value.type === "link" &&
    ["image", "video", "document"].includes(String(value.kind)) &&
    typeof value.link === "string" &&
    (value.filename === undefined || typeof value.filename === "string")
  );
}
function authentication(value: unknown): boolean {
  return (
    record(value) &&
    typeof value.add_security_recommendation === "boolean" &&
    (value.code_expiration_minutes === undefined ||
      typeof value.code_expiration_minutes === "number") &&
    (value.button_text === undefined || typeof value.button_text === "string")
  );
}
function renderedButton(value: unknown): boolean {
  if (!record(value)) return false;
  if (value.type === "copy_code") return typeof value.code === "string";
  if (value.type === "otp")
    return typeof value.text === "string" && typeof value.code === "string";
  if (value.type === "request_contact_info") return true;
  if (typeof value.text !== "string") return false;
  if (value.type === "booking_status")
    return (
      record(value.booking) &&
      typeof value.booking.start_datetime === "string" &&
      [
        "end_datetime",
        "location",
        "phone_number",
        "email",
        "booking_url",
        "booking_management_url",
        "notes",
      ].every(
        (key) =>
          value.booking !== null &&
          record(value.booking) &&
          (value.booking[key] === undefined ||
            typeof value.booking[key] === "string"),
      )
    );
  if (value.type === "flow" || value.type === "spm") return true;
  if (value.type === "catalog")
    return (
      value.thumbnail_product_retailer_id === undefined ||
      typeof value.thumbnail_product_retailer_id === "string"
    );
  if (value.type === "mpm")
    return (
      typeof value.thumbnail_product_retailer_id === "string" &&
      productSections(value.sections)
    );
  if (value.type === "voice_call")
    return (
      integer(value.ttl_minutes) &&
      (value.payload === undefined || typeof value.payload === "string")
    );
  if (value.type === "quick_reply") return typeof value.payload === "string";
  if (value.type === "url") return typeof value.url === "string";
  return (
    value.type === "phone_number" && typeof value.phone_number === "string"
  );
}
function sentMedia(value: unknown): value is SentMedia {
  return (
    record(value) &&
    typeof value.id === "string" &&
    ["image", "document", "audio", "video", "sticker"].includes(
      String(value.kind),
    ) &&
    typeof value.filename === "string" &&
    typeof value.mime_type === "string" &&
    typeof value.sha256 === "string" &&
    (value.link === undefined
      ? /^[a-f0-9]{64}$/.test(value.sha256)
      : typeof value.link === "string" &&
        (value.sha256 === "" || /^[a-f0-9]{64}$/.test(value.sha256))) &&
    integer(value.file_size) &&
    (value.voice === undefined || typeof value.voice === "boolean")
  );
}
function rich(value: unknown): value is RichContent {
  if (!record(value)) return false;
  if (value.type === "reaction")
    return (
      record(value.data) &&
      typeof value.data.message_id === "string" &&
      typeof value.data.emoji === "string"
    );
  if (value.type === "interactive") return isInteractive(value.data);
  if (value.type === "nfm_reply")
    return (
      record(value.data) &&
      value.data.name === "flow" &&
      typeof value.data.body === "string" &&
      typeof value.data.response_json === "string"
    );
  if (value.type === "reply") return isInteractiveReply(value.data);
  if (value.type === "contact_share")
    return record(value.data) && typeof value.data.wa_id === "string";
  if (value.type === "button")
    return (
      record(value.data) &&
      typeof value.data.payload === "string" &&
      typeof value.data.text === "string"
    );
  if (value.type === "location")
    return (
      record(value.data) &&
      typeof value.data.latitude === "number" &&
      Number.isFinite(value.data.latitude) &&
      Math.abs(value.data.latitude) <= 90 &&
      typeof value.data.longitude === "number" &&
      Number.isFinite(value.data.longitude) &&
      Math.abs(value.data.longitude) <= 180 &&
      ["name", "address"].every(
        (key) =>
          value.data !== null &&
          record(value.data) &&
          (value.data[key] === undefined ||
            typeof value.data[key] === "string"),
      )
    );
  const stringMap = (value: unknown) =>
    record(value) &&
    Object.values(value).every((field) => typeof field === "string");
  return (
    value.type === "contacts" &&
    Array.isArray(value.data) &&
    value.data.length >= 1 &&
    value.data.length <= 10 &&
    value.data.every(
      (contact) =>
        record(contact) &&
        stringMap(contact.name) &&
        record(contact.name) &&
        typeof contact.name.formatted_name === "string" &&
        ["phones", "emails", "addresses", "urls"].every(
          (key) =>
            contact[key] === undefined ||
            (Array.isArray(contact[key]) &&
              contact[key].length <= 10 &&
              contact[key].every(stringMap)),
        ) &&
        (contact.org === undefined || stringMap(contact.org)) &&
        (contact.birthday === undefined ||
          typeof contact.birthday === "string"),
    )
  );
}
function statusJournal(
  value: unknown,
  direction: unknown,
  status: unknown,
  errorCode: unknown,
): boolean {
  if (
    !record(value) ||
    typeof value.complete !== "boolean" ||
    !Array.isArray(value.entries) ||
    value.entries.length < 1 ||
    value.entries.length > 5
  )
    return false;
  const next: Record<string, string[]> = {
    accepted: ["sent", "failed"],
    sent: ["delivered", "failed"],
    delivered: ["read"],
    read: ["played"],
    played: [],
    failed: [],
  };
  if (
    !value.entries.every(
      (entry: unknown) =>
        record(entry) &&
        typeof entry.status === "string" &&
        Object.hasOwn(next, entry.status) &&
        integer(entry.timestamp) &&
        entry.timestamp >= 0 &&
        typeof entry.origin === "string" &&
        ["transition", "recovery"].includes(entry.origin) &&
        (entry.error_code === undefined ||
          (integer(entry.error_code) && entry.error_code >= 0)) &&
        (entry.status === "failed" || entry.error_code === undefined) &&
        (entry.origin !== "recovery" ||
          (entry.status === "failed" && entry.error_code === 131000)) &&
        (direction !== "inbound" ||
          ["delivered", "read"].includes(String(entry.status))),
    )
  )
    return false;
  const entries = value.entries as Record<string, unknown>[];
  if (
    value.complete &&
    entries[0]!.status !== (direction === "outbound" ? "accepted" : "delivered")
  )
    return false;
  if (
    entries.some(
      (entry, index) =>
        index > 0 &&
        !next[String(entries[index - 1]!.status)]!.includes(
          String(entry.status),
        ),
    )
  )
    return false;
  const last = entries[entries.length - 1]!;
  return last.status === status && last.error_code === errorCode;
}
function message(value: unknown): value is Message {
  if (!record(value)) return false;
  const error = value.error;
  const errorCode = record(error) ? error.code : undefined;
  return (
    (value.status_journal === undefined ||
      statusJournal(
        value.status_journal,
        value.direction,
        value.status,
        errorCode,
      )) &&
    (value.recipient_identity_key_hash === undefined ||
      typeof value.recipient_identity_key_hash === "string") &&
    typeof value.id === "string" &&
    typeof value.phone_number_id === "string" &&
    typeof value.wa_id === "string" &&
    (value.direction === "inbound" || value.direction === "outbound") &&
    typeof value.body === "string" &&
    (value.template === undefined || renderedTemplate(value.template)) &&
    (value.media === undefined || sentMedia(value.media)) &&
    (value.flow === undefined || isSentFlow(value.flow)) &&
    (value.rich === undefined || rich(value.rich)) &&
    [value.template, value.media, value.rich, value.flow].filter(
      (item) => item !== undefined,
    ).length <= 1 &&
    ["accepted", "sent", "delivered", "read", "played", "failed"].includes(
      String(value.status),
    ) &&
    typeof value.timestamp === "string" &&
    (value.callback_data === null || typeof value.callback_data === "string") &&
    (value.reply_to === null || typeof value.reply_to === "string") &&
    (error === null ||
      (record(error) &&
        integer(error.code) &&
        typeof error.title === "string" &&
        typeof error.message === "string" &&
        record(error.error_data) &&
        typeof error.error_data.details === "string"))
  );
}
function webhook(value: unknown): value is Webhook {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.timestamp === "string" &&
    [
      "no_endpoint",
      "not_subscribed",
      "pending",
      "sending",
      "retrying",
      "delivered",
      "failed",
      "queue_full",
      "dropped",
    ].includes(String(value.status)) &&
    typeof value.body === "string" &&
    (value.scenario === undefined ||
      (record(value.scenario) &&
        integer(value.scenario.seed) &&
        value.scenario.seed <= 4294967295 &&
        integer(value.scenario.sequence) &&
        value.scenario.sequence >= 1 &&
        value.scenario.sequence <= 1000 &&
        integer(value.scenario.delay_ms) &&
        value.scenario.delay_ms <= 60000 &&
        integer(value.scenario.copies) &&
        value.scenario.copies <= 2 &&
        typeof value.scenario.dropped === "boolean" &&
        (value.scenario.dropped
          ? value.scenario.copies === 0
          : value.scenario.copies >= 1))) &&
    (value.test === undefined ||
      (record(value.test) &&
        typeof value.test.field === "string" &&
        typeof value.test.version === "string" &&
        typeof value.test.scenario === "string" &&
        (value.test.phone_number_id === undefined ||
          typeof value.test.phone_number_id === "string"))) &&
    (value.missing_subscription === undefined ||
      (record(value.missing_subscription) &&
        typeof value.missing_subscription.waba === "boolean" &&
        (value.missing_subscription.field === undefined ||
          typeof value.missing_subscription.field === "string"))) &&
    (value.endpoint === null || typeof value.endpoint === "string") &&
    Array.isArray(value.attempts) &&
    value.attempts.every(attempt) &&
    integer(value.total_attempts) &&
    record(value.headers) &&
    Object.values(value.headers).every((header) => typeof header === "string")
  );
}
function business(value: unknown): value is Business {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string"
  );
}
function waba(value: unknown): value is Waba {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.business_id === "string" &&
    typeof value.name === "string" &&
    (value.catalog_id === null || typeof value.catalog_id === "string")
  );
}
function subscription(value: unknown): value is SubscriptionView {
  return (
    record(value) &&
    (value.app_callback === null || typeof value.app_callback === "string") &&
    (value.waba_callback === null || typeof value.waba_callback === "string") &&
    Array.isArray(value.bindings) &&
    value.bindings.every(
      (binding) =>
        record(binding) &&
        typeof binding.app_id === "string" &&
        typeof binding.waba_id === "string" &&
        typeof binding.subscribed === "boolean" &&
        (binding.callback === null || typeof binding.callback === "string"),
    ) &&
    typeof value.subscribed === "boolean" &&
    Array.isArray(value.fields) &&
    value.fields.every((field) => typeof field === "string") &&
    (value.versions === undefined ||
      (record(value.versions) &&
        Object.entries(value.versions).every(
          ([field, version]) =>
            (value.fields as unknown[]).includes(field) &&
            typeof version === "string",
        ))) &&
    record(value.phone_callbacks) &&
    Object.values(value.phone_callbacks).every((url) => typeof url === "string")
  );
}
const FAULT_MESSAGE_TYPES = [
  "text",
  "template",
  "image",
  "document",
  "audio",
  "video",
  "sticker",
  "location",
  "contacts",
  "interactive",
  "reaction",
];
function fault(value: unknown): value is Fault {
  return (
    record(value) &&
    typeof value.id === "string" &&
    (value.recipient === null || typeof value.recipient === "string") &&
    FAULT_MESSAGE_TYPES.includes(String(value.message_type)) &&
    integer(value.remaining) &&
    integer(value.code) &&
    (value.mode === "sync" || value.mode === "async")
  );
}
function attempt(value: unknown): value is Attempt {
  return (
    record(value) &&
    (value.scenario_copy === undefined ||
      (integer(value.scenario_copy) && value.scenario_copy <= 1)) &&
    integer(value.number) &&
    typeof value.timestamp === "string" &&
    integer(value.duration_ms) &&
    typeof value.endpoint === "string" &&
    (value.status_code === null ||
      (integer(value.status_code) &&
        value.status_code >= 100 &&
        value.status_code <= 599)) &&
    (value.error === null ||
      ["network", "timeout", "response_too_large", "client"].includes(
        String(value.error),
      ))
  );
}
/** Mirrors `TYPING_CAPACITY` in `src/activity.rs`. */
export const TYPING_CAPACITY = 4096;

function typing(
  value: unknown,
): value is { phone_number_id: string; wa_id: string } {
  return (
    record(value) &&
    typeof value.phone_number_id === "string" &&
    typeof value.wa_id === "string"
  );
}
function typingChange(
  value: unknown,
): value is { phone_number_id: string; wa_id: string; active: boolean } {
  return (
    typing(value) && "active" in value && typeof value.active === "boolean"
  );
}

function snapshot(value: unknown): value is Snapshot {
  if (
    !record(value) ||
    !record(value.data) ||
    !record(value.settings) ||
    !Array.isArray(value.requests)
  )
    return false;
  const data = value.data;
  return (
    typeof data.app_id === "string" &&
    typeof data.waba_id === "string" &&
    typeof data.catalog_id === "string" &&
    record(data.businesses) &&
    Object.values(data.businesses).every(business) &&
    record(data.wabas) &&
    Object.values(data.wabas).every(waba) &&
    record(data.catalogs) &&
    Object.values(data.catalogs).every(
      (item) =>
        record(item) &&
        typeof item.id === "string" &&
        typeof item.business_id === "string" &&
        typeof item.name === "string",
    ) &&
    record(data.phone_numbers) &&
    Object.values(data.phone_numbers).every(phoneNumber) &&
    record(data.blocked_users) &&
    Object.values(data.blocked_users).every(
      (users) =>
        Array.isArray(users) && users.every((user) => typeof user === "string"),
    ) &&
    record(data.templates) &&
    Object.values(data.templates).every(template) &&
    (data.flows === undefined ||
      (record(data.flows) && Object.values(data.flows).every(flow))) &&
    record(data.qr_codes) &&
    Object.values(data.qr_codes).every(qr) &&
    record(data.phone_settings) &&
    Object.values(data.phone_settings).every(phoneSettings) &&
    record(data.media) &&
    Object.values(data.media).every(media) &&
    record(data.sessions) &&
    Object.values(data.sessions).every(
      (session) =>
        record(session) &&
        typeof session.wa_id === "string" &&
        typeof session.name === "string" &&
        typeof session.online === "boolean",
    ) &&
    ["lenient", "strict"].includes(String(value.settings.auth_mode)) &&
    value.requests.every(request) &&
    (data.typing === undefined ||
      (Array.isArray(data.typing) &&
        data.typing.length <= TYPING_CAPACITY &&
        data.typing.every(typing))) &&
    (data.calls === undefined ||
      (Array.isArray(data.calls) && data.calls.every(call))) &&
    Array.isArray(data.messages) &&
    data.messages.every(message) &&
    Array.isArray(data.webhooks) &&
    data.webhooks.every(webhook) &&
    subscription(data.subscriptions) &&
    Array.isArray(data.faults) &&
    data.faults.every(fault) &&
    integer(value.settings.sent_delay_ms) &&
    integer(value.settings.delivered_delay_ms) &&
    typeof value.settings.enforce_window === "boolean" &&
    settings(value.settings)
  );
}

function settings(value: unknown): value is Snapshot["settings"] {
  return (
    record(value) &&
    ["lenient", "strict"].includes(String(value.auth_mode)) &&
    [
      "sent_delay_ms",
      "delivered_delay_ms",
      "template_review_delay_ms",
      "auto_read_delay_ms",
    ].every((key) => integer(value[key]) && (value[key] as number) <= 60000) &&
    ["webhook_timeout_ms", "webhook_retry_delay_ms"].every(
      (key) =>
        integer(value[key]) &&
        (value[key] as number) >= 1 &&
        (value[key] as number) <= 10000,
    ) &&
    integer(value.webhook_max_attempts) &&
    value.webhook_max_attempts >= 1 &&
    value.webhook_max_attempts <= 5 &&
    [
      "enforce_window",
      "auto_create_sessions",
      "auto_review_templates",
      "auto_read",
    ].every((key) => typeof value[key] === "boolean")
  );
}

function phoneNumber(value: unknown): value is PhoneNumber {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.waba_id === "string" &&
    typeof value.display_phone_number === "string" &&
    typeof value.verified_name === "string"
  );
}

export function parseEvent(text: string): LiveEvent {
  const value: unknown = JSON.parse(text);
  if (record(value) && integer(value.id)) {
    if (value.type === "business_changed" && business(value.data))
      return { id: value.id, type: "business_changed", data: value.data };
    if (value.type === "business_deleted" && typeof value.data === "string")
      return { id: value.id, type: "business_deleted", data: value.data };
    if (value.type === "waba_changed" && waba(value.data))
      return { id: value.id, type: "waba_changed", data: value.data };
    if (value.type === "waba_deleted" && typeof value.data === "string")
      return { id: value.id, type: "waba_deleted", data: value.data };
    if (
      value.type === "snapshot" &&
      record(value.data) &&
      snapshot(value.data.state) &&
      integer(value.data.missed_events)
    ) {
      return {
        id: value.id,
        type: "snapshot",
        data: {
          state: value.data.state,
          missed_events: value.data.missed_events,
        },
      };
    }
    if (
      value.type === "phone_created" &&
      record(value.data) &&
      phoneNumber(value.data.phone) &&
      phoneSettings(value.data.settings) &&
      record(value.data.settings) &&
      value.data.settings.phone_number_id === value.data.phone.id
    )
      return {
        id: value.id,
        type: "phone_created",
        data: {
          phone: value.data.phone,
          settings: {
            ...value.data.settings,
            phone_number_id: value.data.phone.id,
          },
        },
      };
    if (value.type === "state_reset" && snapshot(value.data))
      return { id: value.id, type: "state_reset", data: value.data };
    if (value.type === "template_changed" && template(value.data))
      return { id: value.id, type: "template_changed", data: value.data };
    if (value.type === "flow_changed" && flow(value.data))
      return { id: value.id, type: "flow_changed", data: value.data };
    if (value.type === "flow_deleted" && typeof value.data === "string")
      return { id: value.id, type: "flow_deleted", data: value.data };
    if (value.type === "template_deleted" && typeof value.data === "string")
      return { id: value.id, type: "template_deleted", data: value.data };
    if (value.type === "qr_changed" && qr(value.data))
      return { id: value.id, type: "qr_changed", data: value.data };
    if (value.type === "qr_deleted" && typeof value.data === "string")
      return { id: value.id, type: "qr_deleted", data: value.data };
    if (
      value.type === "blocklist_changed" &&
      record(value.data) &&
      typeof value.data.phone_number_id === "string" &&
      Array.isArray(value.data.users) &&
      value.data.users.every((user): user is string => typeof user === "string")
    )
      return {
        id: value.id,
        type: "blocklist_changed",
        data: {
          phone_number_id: value.data.phone_number_id,
          users: value.data.users,
        },
      };
    if (
      value.type === "phone_changed" &&
      phoneSettings(value.data) &&
      record(value.data) &&
      typeof value.data.phone_number_id === "string"
    )
      return {
        id: value.id,
        type: "phone_changed",
        data: { ...value.data, phone_number_id: value.data.phone_number_id },
      };
    if (value.type === "phone_number_changed" && phoneNumber(value.data))
      return { id: value.id, type: "phone_number_changed", data: value.data };
    if (value.type === "media_stored" && media(value.data))
      return { id: value.id, type: "media_stored", data: value.data };
    if (value.type === "media_deleted" && typeof value.data === "string")
      return { id: value.id, type: "media_deleted", data: value.data };
    if (value.type === "call_changed" && call(value.data))
      return { id: value.id, type: "call_changed", data: value.data };
    if (value.type === "typing_changed" && typingChange(value.data))
      return {
        id: value.id,
        type: "typing_changed",
        data: {
          phone_number_id: value.data.phone_number_id,
          wa_id: value.data.wa_id,
          active: value.data.active,
        },
      };
    if (value.type === "message_changed" && message(value.data))
      return { id: value.id, type: "message_changed", data: value.data };
    if (value.type === "settings_changed" && settings(value.data))
      return { id: value.id, type: "settings_changed", data: value.data };
    if (value.type === "session_deleted" && typeof value.data === "string")
      return { id: value.id, type: "session_deleted", data: value.data };
    if (value.type === "session_changed" && session(value.data))
      return { id: value.id, type: "session_changed", data: value.data };
    if (
      (value.type === "webhook_recorded" || value.type === "webhook_updated") &&
      webhook(value.data)
    )
      return { id: value.id, type: value.type, data: value.data };
    if (value.type === "subscriptions_changed" && subscription(value.data))
      return { id: value.id, type: "subscriptions_changed", data: value.data };
    if (
      value.type === "faults_changed" &&
      Array.isArray(value.data) &&
      value.data.every(fault)
    )
      return { id: value.id, type: "faults_changed", data: value.data };
    if (value.type === "request_recorded" && request(value.data))
      return { id: value.id, type: "request_recorded", data: value.data };
  }
  throw new Error(
    "The live stream sent an unsupported event. Reconnecting to restore state.",
  );
}
