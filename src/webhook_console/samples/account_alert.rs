//! The published deferred-limit example, scoped to the chosen WABA's portfolio.
//! This sample does not evaluate eligibility or change account/phone limits.
use crate::{engine::EngineError, model::Db};
use serde_json::{Value, json};
pub(super) fn value(db: &Db, waba_id: &str, scenario: &str) -> Result<Value, EngineError> {
    if scenario != "capabilities_deferred" {
        return Err(EngineError::Invalid("Unsupported account alert sample."));
    }
    let business = db
        .wabas
        .get(waba_id)
        .and_then(|waba| db.businesses.get(&waba.business_id))
        .ok_or(EngineError::Invalid(
            "Choose a WABA with an existing business portfolio.",
        ))?;
    Ok(json!({"entity_type":"BUSINESS", "entity_id":business.id,
        "alert_info":{"alert_severity":"WARNING", "alert_status":"ACTIVE",
            "alert_type":"INCREASED_CAPABILITIES_ELIGIBILITY_DEFERRED",
            "alert_description":format!("Limits cannot be increased for your business {}. Use WhatsApp Business platform actively for several days and follow our messaging policies.",business.name)}}))
}
