//! Supported field/version contracts and capability metadata.
use crate::engine::EngineError;
use axum::Json;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) const VERSION: &str = "v26.0";
#[derive(Serialize)]
pub(crate) struct Field {
    pub(super) name: &'static str,
    description: &'static str,
    versions: [&'static str; 1],
    live: bool,
    requires_phone: bool,
    requires_flow: bool,
    pub(super) scenarios: &'static [&'static str],
}
const fn field(
    name: &'static str,
    description: &'static str,
    live: bool,
    scenarios: &'static [&'static str],
) -> Field {
    Field {
        name,
        description,
        versions: [VERSION],
        live,
        requires_phone: matches!(
            name.as_bytes(),
            b"messages"
                | b"calls"
                | b"phone_number_quality_update"
                | b"user_preferences"
                | b"smb_message_echoes"
                | b"smb_app_state_sync"
                | b"history"
        ),
        requires_flow: matches!(name.as_bytes(), b"flows"),
        scenarios,
    }
}
pub(super) const FIELDS: &[Field] = &[
    field(
        "messages",
        "Incoming messages and outgoing delivery statuses",
        true,
        &[
            "received",
            "sent",
            "delivered",
            "read",
            "failed",
            "call_permission_reply",
            "user_changed_number",
            "user_changed_user_id",
        ],
    ),
    field(
        "message_template_status_update",
        "Template review and lifecycle decisions",
        true,
        &["approved", "rejected", "paused", "disabled"],
    ),
    field(
        "account_alerts",
        "Synthetic deferred portfolio limit alert; does not change limits",
        false,
        &["capabilities_deferred"],
    ),
    field(
        "account_review_update",
        "Synthetic account review decisions; do not change account state",
        false,
        &["approved", "rejected", "pending", "deferred"],
    ),
    field(
        "account_settings_update",
        "Account settings updates (not implemented)",
        false,
        &[],
    ),
    field(
        "account_update",
        "Account lifecycle and policy samples; verified app callback required",
        false,
        &[
            "account_deleted",
            "account_restriction",
            "account_violation",
        ],
    ),
    field(
        "automatic_events",
        "Automatic events (not implemented)",
        false,
        &[],
    ),
    field(
        "business_capability_update",
        "Business capability updates (not implemented)",
        false,
        &[],
    ),
    field(
        "business_status_update",
        "Business status updates (not implemented)",
        false,
        &[],
    ),
    field(
        "message_template_quality_update",
        "Synthetic template quality notification; does not change templates",
        false,
        &["green_to_yellow"],
    ),
    field(
        "template_category_update",
        "Synthetic category change notifications; do not recategorize templates",
        false,
        &["impending", "changed"],
    ),
    field(
        "message_template_components_update",
        "Synthetic template component changes; do not edit templates",
        false,
        &["body_only", "with_buttons"],
    ),
    field(
        "phone_number_name_update",
        "Display name review outcomes; verified app callback required",
        true,
        &[],
    ),
    field(
        "phone_number_quality_update",
        "Phone onboarding and throughput samples; verified app callback required",
        false,
        &["onboarding", "throughput_upgrade"],
    ),
    field(
        "flows",
        "Flow status changes on create, publish and deprecate; endpoint and version alerts as samples only",
        true,
        &[
            "client_error_rate",
            "endpoint_error_rate",
            "endpoint_latency",
            "endpoint_availability",
            "version_expiry_warning",
        ],
    ),
    field(
        "calls",
        "Call connect, terminate and status events for user- and business-initiated calls (signaling only, no media)",
        true,
        &[
            "connect",
            "terminate",
            "business_connect",
            "ringing",
            "accepted",
            "rejected",
        ],
    ),
    field(
        "smb_message_echoes",
        "Synthetic business-app message echoes; do not send or modify messages",
        false,
        &["text", "text_private", "revoke"],
    ),
    field(
        "user_preferences",
        "Synthetic marketing stop/resume notifications; do not change delivery preferences",
        false,
        &["stop", "resume"],
    ),
    field(
        "smb_app_state_sync",
        "Synthetic business-app contact sync; does not change contacts",
        false,
        &["add", "remove", "add_private", "remove_private"],
    ),
    field(
        "history",
        "Synthetic business-app history and consent notifications; does not import history",
        false,
        &["thread", "thread_private", "declined"],
    ),
    field("security", "Security events (not implemented)", false, &[]),
];
pub(crate) fn definition(name: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|field| field.name == name)
}
pub(crate) fn validate_settings(
    fields: &BTreeSet<String>,
    versions: &BTreeMap<String, String>,
) -> Result<(), EngineError> {
    if fields.iter().any(|name| definition(name).is_none())
        || versions
            .iter()
            .any(|(name, version)| !fields.contains(name) || version != VERSION)
    {
        return Err(EngineError::Invalid(
            "Choose known webhook fields with supported version v26.0.",
        ));
    }
    Ok(())
}
pub(crate) async fn catalog() -> Json<Value> {
    Json(json!({"data": FIELDS}))
}
