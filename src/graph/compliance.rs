//! `GET/POST /{phone}/business_compliance_info`: a number's legal entity details, as
//! Meta's reference documents them. Rules live in `palomar_domain::compliance`; every
//! validation failure is Graph's invalid-parameter error (code 100), because Meta
//! documents no other. Before any write, a read returns the shape of Meta's example for a
//! number with nothing set: `is_registered` false and every other detail null.

use axum::http::Method;
use serde_json::{Map, Value, json};

use crate::{engine::EngineError, params::Params, phone::Command, state::AppState};
use palomar_domain::compliance::{ComplianceInfo, ComplianceRequest};

/// Fields a read may select; `whatsapp_business_account_id` is always returned.
const FIELDS: [&str; 7] = [
    "messaging_product",
    "entity_name",
    "entity_type",
    "entity_type_custom",
    "is_registered",
    "grievance_officer_details",
    "customer_care_details",
];

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match *method {
        Method::GET => read(state, id, params),
        Method::POST => {
            let body: Map<String, Value> = params
                .entries()
                .filter(|(key, _)| key.as_str() != "access_token")
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let request: ComplianceRequest = serde_json::from_value(Value::Object(body))
                .map_err(|_| {
                    EngineError::Parameter(
                        "business_compliance_info accepts messaging_product, entity_name, entity_type, entity_type_custom, is_registered, grievance_officer_details, and customer_care_details with the documented types.",
                    )
                })?;
            let info =
                ComplianceInfo::new(request).map_err(|error| EngineError::Parameter(error.0))?;
            state.update_phone(id, Command::SetCompliance(Box::new(info)))?;
            Ok(json!({"success": true}))
        }
        _ => Err(EngineError::Invalid("Unsupported phone operation.")),
    }
}

fn read(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let waba = db.phone_waba(id)?;
    let settings = db
        .phone_settings
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?;
    let mut item = json!({
        "whatsapp_business_account_id": waba,
        "messaging_product": "whatsapp",
        "entity_name": null,
        "entity_type": null,
        "entity_type_custom": null,
        "is_registered": false,
        "grievance_officer_details": null,
        "customer_care_details": null,
    });
    if let Some(info) = settings.compliance() {
        item["entity_name"] = json!(info.entity_name);
        item["entity_type"] = json!(info.entity_type);
        item["entity_type_custom"] = json!(info.entity_type_custom);
        item["is_registered"] = json!(info.is_registered.unwrap_or(false));
        item["grievance_officer_details"] = json!(info.grievance_officer_details);
        item["customer_care_details"] = json!(info.customer_care_details);
    }
    if let Some(fields) = params.fields() {
        let selected: Vec<_> = fields.split(',').map(str::trim).collect();
        if selected.iter().any(|field| !FIELDS.contains(field)) {
            return Err(EngineError::Parameter("An unknown field was requested."));
        }
        if let Some(object) = item.as_object_mut() {
            object.retain(|key, _| {
                key == "whatsapp_business_account_id" || selected.contains(&key.as_str())
            });
        }
    }
    Ok(json!({"data": [item]}))
}
