//! Read-only node fields that Meta derives from account state rather than storing directly.
//!
//! Shapes follow Meta's health-status, messaging-limits and webhook-override guides. The
//! emulator never throttles or restricts an account, so health is always `AVAILABLE`.

use std::fmt::Write;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::model::Db;

/// `messaging_limit_tier` is deprecated; Meta returns this field on phone and WABA nodes.
pub(super) const MESSAGING_LIMIT: &str = "TIER_250";

/// Health for a phone (`Some`) or a whole WABA (`None`). Meta always includes the WABA,
/// business and app entities.
pub(super) fn health_status(db: &Db, waba_id: &str, phone: Option<&str>) -> Value {
    let business = db
        .wabas
        .get(waba_id)
        .map_or("", |waba| waba.business_id.as_str());
    let entity = |kind: &str, id: &str| json!({"entity_type": kind, "id": id, "can_send_message": "AVAILABLE"});
    let mut entities = Vec::with_capacity(4);
    if let Some(phone) = phone {
        entities.push(entity("PHONE_NUMBER", phone));
    }
    entities.extend([
        entity("WABA", waba_id),
        entity("BUSINESS", business),
        entity("APP", &db.app_id),
    ]);
    json!({"can_send_message": "AVAILABLE", "entities": entities})
}

/// `GET /{phone}?fields=webhook_configuration`: each level appears only when it is set.
pub(super) fn webhook_configuration(db: &Db, waba_id: &str, phone: &str) -> Value {
    let subscriptions = &db.subscriptions;
    let mut levels = Map::new();
    if let Some(endpoint) = subscriptions.phones.get(phone) {
        levels.insert("phone_number".into(), endpoint.display().into());
    }
    if let Some(endpoint) = subscriptions
        .binding(waba_id)
        .and_then(|binding| binding.callback.as_ref())
    {
        levels.insert(
            "whatsapp_business_account".into(),
            endpoint.display().into(),
        );
    }
    if let Some(endpoint) = &subscriptions.app {
        levels.insert("application".into(), endpoint.display().into());
    }
    Value::Object(levels)
}

/// Every readable WABA field; callers trim it to the requested `fields`.
pub(super) fn waba_details(db: &Db, waba: &crate::accounts::Waba) -> Value {
    let id = waba.id.as_str();
    let mut details = json!({
        "id": id,
        "name": waba.name,
        "timezone_id": waba.timezone_id(),
        "message_template_namespace": template_namespace(id),
        "account_review_status": "APPROVED",
        "business_verification_status": "verified",
        "whatsapp_business_manager_messaging_limit": MESSAGING_LIMIT,
        "health_status": health_status(db, id, None),
        // Meta's sample also carries a marketing-messages onboarding status, which
        // Palomar does not model.
    });
    // Omitted, not null, if the owning business is missing; validated ownership makes
    // that unreachable with seeded data.
    if let Some(owner) = owner_business_info(db, id) {
        details["owner_business_info"] = owner;
    }
    details
}

fn owner_business_info(db: &Db, waba_id: &str) -> Option<Value> {
    db.wabas
        .get(waba_id)
        .and_then(|waba| db.businesses.get(&waba.business_id))
        .map(|business| json!({"id": business.id, "name": business.name}))
}

/// A stable namespace per WABA in Meta's 8-4-4-4-12 underscore-separated hex form.
fn template_namespace(waba_id: &str) -> String {
    let digest = Sha256::digest(waba_id.as_bytes());
    let hex = digest[..16]
        .iter()
        .fold(String::with_capacity(32), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
    format!(
        "{}_{}_{}_{}_{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::template_namespace;

    #[test]
    fn template_namespace_is_stable_and_meta_shaped() {
        let namespace = template_namespace("1000000000000101");
        assert_eq!(namespace, template_namespace("1000000000000101"));
        assert_ne!(namespace, template_namespace("1000000000000102"));
        let groups: Vec<_> = namespace.split('_').map(str::len).collect();
        assert_eq!(groups, [8, 4, 4, 4, 12]);
        assert!(
            namespace
                .bytes()
                .all(|b| b == b'_' || b.is_ascii_hexdigit())
        );
    }
}
