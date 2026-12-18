import type { Interactive, InteractiveReply } from "./interactive";
// Runtime validation keeps protocol failures from silently corrupting the visible state.
export interface Business {
  id: string;
  name: string;
}
export interface Waba {
  id: string;
  business_id: string;
  name: string;
  catalog_id: string | null;
}
export interface Catalog {
  id: string;
  business_id: string;
  name: string;
}
export interface PhoneNumber {
  waba_id: string;
  id: string;
  display_phone_number: string;
  verified_name: string;
}
export type TemplateStatus =
  "PENDING" | "APPROVED" | "REJECTED" | "PAUSED" | "DISABLED" | "ARCHIVED";
export type ParameterFormat = "POSITIONAL" | "NAMED";
export type HeaderFormat =
  "TEXT" | "IMAGE" | "VIDEO" | "DOCUMENT" | "LOCATION" | "PRODUCT";
export interface NamedExample {
  param_name: string;
  example: string;
}
export type TemplateComponent =
  | {
      type: "HEADER";
      format: HeaderFormat;
      // Only TEXT headers have text; media headers carry an upload handle.
      text?: string;
      example?: {
        header_text?: string[];
        header_text_named_params?: NamedExample[];
        header_handle?: string[];
      };
    }
  | {
      type: "BODY";
      text: string;
      example?: {
        body_text?: string[][];
        body_text_named_params?: NamedExample[];
      };
    }
  | { type: "FOOTER"; text: string }
  | { type: "BUTTONS"; buttons: TemplateButton[] }
  // Meta spells these two component types in lowercase.
  | { type: "call_permission_request" }
  | {
      type: "limited_time_offer";
      limited_time_offer: { text: string; has_expiration?: boolean };
    }
  // Media or product cards; each card holds a header, a body and buttons.
  | { type: "CAROUSEL"; cards: { components: TemplateComponent[] }[] };
export interface BookingUrl {
  url: string;
  example?: string[];
}
export interface BookingDetails {
  start_datetime: string;
  end_datetime?: string;
  location?: string;
  phone_number?: string;
  email?: string;
  booking_url?: string;
  booking_management_url?: string;
  notes?: string;
}
export type TemplateButton =
  | {
      type: "BOOKING_STATUS";
      booking_url?: BookingUrl;
      booking_management_url?: BookingUrl;
      notes?: { text: string };
    }
  | { type: "QUICK_REPLY"; text: string }
  | { type: "URL"; text: string; url: string; example?: string[] }
  | { type: "PHONE_NUMBER"; text: string; phone_number: string }
  | { type: "COPY_CODE"; example: string }
  // A stored FLOW button names its Flow by ID only.
  | {
      type: "FLOW";
      text: string;
      flow_id: string;
      flow_action?: "navigate" | "data_exchange";
      navigate_screen?: string;
    }
  | { type: "VOICE_CALL"; text?: string; ttl_minutes?: number }
  | { type: "REQUEST_CONTACT_INFO" }
  // Catalog buttons: the catalog, the products a send lists, or one product.
  | { type: "CATALOG" | "MPM" | "SPM"; text: string };
export interface Template {
  waba_id: string;
  id: string;
  name: string;
  language: string;
  category: "MARKETING" | "UTILITY" | "AUTHENTICATION";
  parameter_format: ParameterFormat;
  status: TemplateStatus;
  components: TemplateComponent[];
  rejected_reason: string | null;
  /** Set only for AUTHENTICATION templates, whose components are then empty. */
  authentication?: Authentication;
  /** A custom time-to-live in seconds; absent means the category default. */
  message_send_ttl_seconds?: number;
}
export interface Authentication {
  add_security_recommendation: boolean;
  code_expiration_minutes?: number;
  button_text?: string;
}
export interface QrCode {
  code: string;
  phone_number_id: string;
  prefilled_message: string;
  deep_link_url: string;
}
export interface BusinessProfile {
  messaging_product: "whatsapp";
  about: string;
  address: string;
  description: string;
  email: string;
  websites: string[];
  vertical: string;
  profile_picture_url: string;
}
export interface BotCommand {
  command_name: string;
  command_description: string;
}
/** Welcome-message toggle, ice breakers (`prompts`), and commands of one number. */
export interface ConversationalAutomation {
  enable_welcome_message: boolean;
  prompts: string[];
  commands: BotCommand[];
}
export interface PhoneSettings {
  registration: "registered" | "deregistered";
  verification:
    | { status: "verified" }
    | { status: "unverified" }
    | { status: "code_requested"; expires_at: number };
  two_step_enabled: boolean;
  profile: BusinessProfile;
  search_visibility: "VISIBLE" | "HIDDEN";
  /** The display name last requested with `new_display_name`, and its review. */
  name_change: {
    display_name: string;
    status: "PENDING_REVIEW" | "APPROVED" | "DECLINED";
  } | null;
  conversational_automation: ConversationalAutomation;
  /** Calling API settings; only `status` drives the simulator. */
  calling?: { status: "ENABLED" | "DISABLED" };
}
export interface PhoneChange extends PhoneSettings {
  phone_number_id: string;
}
export interface Media {
  id: string;
  phone_number_id: string;
  filename: string;
  mime_type: string;
  sha256: string;
  file_size: number;
  created_at: string;
  expires_at?: number;
  use_case?: "call_voicemail_announcement";
}
export interface Session {
  wa_id: string;
  name: string;
  online: boolean;
}
/** A call's signaling state (`palomar_domain::calls::Call`); no media flows. */
export interface Call {
  id: string;
  phone_number_id: string;
  wa_id: string;
  direction: "USER_INITIATED" | "BUSINESS_INITIATED";
  state: "ringing" | "pre_accepted" | "ongoing" | "ended";
  created_at: number;
  start_time?: number;
  end_time?: number;
  end_reason?:
    | "business_rejected"
    | "business_terminated"
    | "user_hung_up"
    | "user_declined"
    | "not_answered";
  answer_sdp?: string;
  biz_opaque_callback_data?: string;
  /** The payload of the call button the user called from. */
  cta_payload?: string;
}
export interface RequestLog {
  timestamp?: string;
  edge?: string;
  waba_id?: string | null;
  id: string;
  method: string;
  route: string;
  status: number;
  error?: { code: number; message: string; details: string };
  /** The fault rule that failed this request; never part of the Graph response. */
  fault?: FiredFault;
}
/** A fault rule as it was when it failed a request; it may since have been removed. */
export interface FiredFault {
  waba_id: string | null;
  id: string;
  message_type: Fault["message_type"];
  recipient: string | null;
}
export type MessageStatus =
  "accepted" | "sent" | "delivered" | "read" | "played" | "failed";
export interface RenderedTemplate {
  id: string;
  name: string;
  language: string;
  category: "MARKETING" | "UTILITY" | "AUTHENTICATION";
  header: string | null;
  header_attachment?: HeaderAttachment;
  footer: string | null;
  buttons?: RenderedButton[];
  limited_time_offer?: RenderedOffer;
  /** Turns the message into a tappable link with a custom title. */
  tap_target_configuration?: TapTarget[];
  call_permission_request?: boolean;
  /** The Flow a FLOW button opens. */
  flow?: import("./flows").SentFlow;
  /** Media or product cards, in card_index order. */
  carousel?: RenderedCard[];
}
export interface RenderedCard {
  card_index: number;
  header: HeaderAttachment;
  body?: string;
  buttons?: RenderedButton[];
}
export interface ProductSection {
  title?: string;
  product_items: { product_retailer_id: string }[];
}
export interface RenderedOffer {
  text: string;
  has_expiration?: boolean;
  /** The offer code's expiration, in UNIX milliseconds. */
  expiration_time_ms: number;
}
export interface TapTarget {
  url: string;
  title: string;
}
// A media header resolved from an upload, a link Palomar downloads before sending, or a map.
export type HeaderAttachment =
  | { type: "media"; media: SentMedia }
  | { type: "link"; kind: MediaKind; link: string; filename?: string }
  | { type: "location"; location: Location }
  | {
      type: "product";
      product: { product_retailer_id: string; catalog_id: string };
    };
export type RenderedButton =
  | { type: "booking_status"; text: string; booking: BookingDetails }
  | { type: "quick_reply"; text: string; payload: string }
  | { type: "url"; text: string; url: string }
  | { type: "phone_number"; text: string; phone_number: string }
  | { type: "copy_code"; code: string }
  | { type: "otp"; text: string; code: string }
  | { type: "flow"; text: string }
  | { type: "voice_call"; text: string; ttl_minutes: number; payload?: string }
  | { type: "request_contact_info" }
  | { type: "catalog"; text: string; thumbnail_product_retailer_id?: string }
  | {
      type: "mpm";
      text: string;
      thumbnail_product_retailer_id: string;
      sections: ProductSection[];
    }
  | { type: "spm"; text: string };
export interface ButtonReply {
  payload: string;
  text: string;
}
export type MediaKind = "image" | "document" | "audio" | "video" | "sticker";
export interface SentMedia {
  id: string;
  kind: MediaKind;
  filename: string;
  mime_type: string;
  sha256: string;
  file_size: number;
  /** Media sent by link: `id` is empty, and type, hash and size stay empty until
   * Palomar downloads the link before sending. */
  link?: string;
  /** Audio sent or received as a voice message rather than a basic audio file. */
  voice?: boolean;
}
export interface Location {
  latitude: number;
  longitude: number;
  name?: string;
  address?: string;
}
export interface Contact {
  name: { formatted_name: string; [key: string]: string };
  phones?: Record<string, string>[];
  emails?: Record<string, string>[];
  addresses?: Record<string, string>[];
  urls?: Record<string, string>[];
  org?: Record<string, string>;
  birthday?: string;
}
export interface Reaction {
  message_id: string;
  emoji: string;
}
export type RichContent =
  | {
      type: "nfm_reply";
      data: { name: string; body: string; response_json: string };
    }
  | { type: "reaction"; data: Reaction }
  | { type: "interactive"; data: Interactive }
  | { type: "reply"; data: InteractiveReply }
  | { type: "location"; data: Location }
  | { type: "contacts"; data: Contact[] }
  /** The user's own number, shared by tapping a request_contact_info button. */
  | { type: "contact_share"; data: { wa_id: string } }
  | { type: "button"; data: ButtonReply };
export interface StatusJournal {
  complete: boolean;
  entries: {
    status: MessageStatus;
    timestamp: number;
    origin: "transition" | "recovery";
    error_code?: number;
  }[];
}
export interface Message {
  /** Local observations in recording order; older records can omit the journal. */
  status_journal?: StatusJournal;
  /** Expected opaque identity supplied on a Graph send, when present. */
  recipient_identity_key_hash?: string;
  waba_id?: string;
  id: string;
  phone_number_id: string;
  wa_id: string;
  direction: "inbound" | "outbound";
  body: string;
  status: MessageStatus;
  timestamp: string;
  error: {
    code: number;
    title: string;
    message: string;
    error_data: { details: string };
  } | null;
  callback_data: string | null;
  reply_to: string | null;
  template?: RenderedTemplate;
  media?: SentMedia;
  flow?: import("./flows").SentFlow;
  rich?: RichContent;
}
export interface Binding {
  app_id: string;
  waba_id: string;
  callback: string | null;
  subscribed: boolean;
}
export interface SubscriptionView {
  bindings: Binding[];
  app_callback: string | null;
  fields: string[];
  versions?: Record<string, string>;
  subscribed: boolean;
  waba_callback: string | null;
  phone_callbacks: Record<string, string>;
}
export interface Fault {
  waba_id?: string | null;
  id: string;
  recipient: string | null;
  message_type:
    | "text"
    | "template"
    | MediaKind
    | "location"
    | "contacts"
    | "interactive"
    | "reaction";
  remaining: number;
  code: number;
  mode: "sync" | "async";
}
export interface Attempt {
  scenario_copy?: number;
  number: number;
  timestamp: string;
  duration_ms: number;
  endpoint: string;
  status_code: number | null;
  error: "network" | "timeout" | "response_too_large" | "client" | null;
}
export interface Webhook {
  test?: {
    field: string;
    version: string;
    scenario: string;
    phone_number_id?: string;
  };
  waba_id?: string;
  id: string;
  timestamp: string;
  status:
    | "no_endpoint"
    | "not_subscribed"
    | "pending"
    | "sending"
    | "retrying"
    | "delivered"
    | "failed"
    | "queue_full"
    | "dropped";
  scenario?: {
    seed: number;
    sequence: number;
    delay_ms: number;
    copies: number;
    dropped: boolean;
  };
  /** Which subscription a `not_subscribed` capture lacks. */
  missing_subscription?: { waba: boolean; field?: string };
  endpoint: string | null;
  attempts: Attempt[];
  total_attempts: number;
  headers: Record<string, string>;
  body: string;
}
export interface Flow {
  id: string;
  waba_id: string;
  name: string;
  categories: string[];
  status: "DRAFT" | "PUBLISHED" | "DEPRECATED";
  endpoint_uri?: string;
  // The definition itself is served by the asset download route.
  asset_bytes: number | null;
  asset_revision: number;
  updated_at: number;
  validation_errors: {
    error: string;
    error_type: string;
    message: string;
    pointers?: { path: string }[];
    line_start: number;
    line_end: number;
    column_start: number;
    column_end: number;
  }[];
}

export interface Snapshot {
  data: {
    businesses: Record<string, Business>;
    wabas: Record<string, Waba>;
    catalogs: Record<string, Catalog>;
    app_id: string;
    waba_id: string;
    catalog_id: string;
    phone_numbers: Record<string, PhoneNumber>;
    phone_settings: Record<string, PhoneSettings>;
    blocked_users: Record<string, string[]>;
    qr_codes: Record<string, QrCode>;
    templates: Record<string, Template>;
    flows?: Record<string, Flow>;
    sessions: Record<string, Session>;
    media: Record<string, Media>;
    typing?: { phone_number_id: string; wa_id: string }[];
    calls?: Call[];
    messages: Message[];
    webhooks: Webhook[];
    subscriptions: SubscriptionView;
    faults: Fault[];
  };
  settings: {
    auth_mode: "lenient" | "strict";
    sent_delay_ms: number;
    delivered_delay_ms: number;
    auto_read: boolean;
    auto_read_delay_ms: number;
    enforce_window: boolean;
    auto_create_sessions: boolean;
    auto_review_templates: boolean;
    template_review_delay_ms: number;
    webhook_timeout_ms: number;
    webhook_max_attempts: number;
    webhook_retry_delay_ms: number;
  };
  requests: RequestLog[];
}
export type LiveEvent =
  | { id: number; type: "call_changed"; data: Call }
  | { id: number; type: "flow_changed"; data: Flow }
  | { id: number; type: "flow_deleted"; data: string }
  | {
      id: number;
      type: "typing_changed";
      data: { phone_number_id: string; wa_id: string; active: boolean };
    }
  | { id: number; type: "business_changed"; data: Business }
  | { id: number; type: "business_deleted"; data: string }
  | { id: number; type: "waba_changed"; data: Waba }
  | { id: number; type: "waba_deleted"; data: string }
  | { id: number; type: "template_changed"; data: Template }
  | { id: number; type: "template_deleted"; data: string }
  | {
      id: number;
      type: "blocklist_changed";
      data: { phone_number_id: string; users: string[] };
    }
  | { id: number; type: "qr_changed"; data: QrCode }
  | { id: number; type: "qr_deleted"; data: string }
  | {
      id: number;
      type: "snapshot";
      data: { state: Snapshot; missed_events: number };
    }
  | { id: number; type: "state_reset"; data: Snapshot }
  | { id: number; type: "settings_changed"; data: Snapshot["settings"] }
  | { id: number; type: "request_recorded"; data: RequestLog }
  | { id: number; type: "phone_changed"; data: PhoneChange }
  | { id: number; type: "phone_number_changed"; data: PhoneNumber }
  | {
      id: number;
      type: "phone_created";
      data: { phone: PhoneNumber; settings: PhoneChange };
    }
  | { id: number; type: "media_stored"; data: Media }
  | { id: number; type: "media_deleted"; data: string }
  | { id: number; type: "message_changed"; data: Message }
  | { id: number; type: "session_changed"; data: Session }
  | { id: number; type: "session_deleted"; data: string }
  | { id: number; type: "webhook_recorded" | "webhook_updated"; data: Webhook }
  | { id: number; type: "subscriptions_changed"; data: SubscriptionView }
  | { id: number; type: "faults_changed"; data: Fault[] };
