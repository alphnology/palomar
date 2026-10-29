//! Version-one ownership is unambiguous only for the original singleton seed.
use super::invalid;
use crate::model::{APP_ID, CATALOG_ID, Db, WABA_ID};
use serde_json::{Value, json};

pub(super) fn decode(bytes: &[u8]) -> std::io::Result<Value> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("Invalid checkpoint JSON."))?;
    match value["version"].as_u64() {
        Some(2) => Ok(value),
        Some(1) => {
            let seed = serde_json::to_value(Db::seeded())
                .map_err(|_| invalid("Cannot construct migration seed."))?;
            let data = value["data"]
                .as_object_mut()
                .ok_or_else(|| invalid("Invalid legacy data."))?;
            if data.get("waba_id") != Some(&json!(WABA_ID))
                || data.get("app_id") != Some(&json!(APP_ID))
                || data.get("catalog_id") != Some(&json!(CATALOG_ID))
            {
                return Err(invalid("Ambiguous legacy ownership."));
            }
            for key in ["businesses", "wabas", "catalogs"] {
                if data.contains_key(key) {
                    return Err(invalid("Legacy checkpoint contains conflicting ownership."));
                }
                data.insert(key.into(), seed[key].clone());
            }
            for key in ["phone_numbers", "templates"] {
                let records = data
                    .get_mut(key)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| invalid("Invalid legacy resources."))?;
                for record in records.values_mut() {
                    assign(record, WABA_ID)?;
                }
            }
            for key in ["messages", "webhooks"] {
                let records = data
                    .get_mut(key)
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| invalid("Invalid legacy history."))?;
                for record in records {
                    if key == "webhooks" {
                        let body: Value = serde_json::from_str(
                            record["body"]
                                .as_str()
                                .ok_or_else(|| invalid("Invalid legacy webhook."))?,
                        )
                        .map_err(|_| invalid("Invalid legacy webhook body."))?;
                        if body["entry"][0]["id"] != WABA_ID {
                            return Err(invalid("Conflicting legacy webhook owner."));
                        }
                    }
                    assign(record, WABA_ID)?;
                }
            }
            let subscriptions = data
                .get_mut("subscriptions")
                .ok_or_else(|| invalid("Missing legacy subscriptions."))?;
            if subscriptions.get("bindings").is_some() {
                return Err(invalid("Unexpected legacy bindings."));
            }
            subscriptions["bindings"] = json!([{ "app_id":APP_ID,"waba_id":WABA_ID,"subscribed":subscriptions["subscribed"],"callback":subscriptions["waba_callback"] }]);
            let callbacks = value["callbacks"]
                .as_object_mut()
                .ok_or_else(|| invalid("Missing legacy callbacks."))?;
            let old = std::mem::take(callbacks);
            for (scope, url) in old {
                let key = match scope.as_str() {
                    "app" => scope,
                    "waba" => format!("waba:{WABA_ID}"),
                    _ => format!("phone:{scope}"),
                };
                callbacks.insert(key, url);
            }
            value["version"] = json!(2);
            Ok(value)
        }
        _ => Err(invalid("Unsupported checkpoint version.")),
    }
}
fn assign(record: &mut Value, waba: &str) -> std::io::Result<()> {
    if !record.is_object() || record.get("waba_id").is_some_and(|owner| owner != waba) {
        return Err(invalid("Conflicting legacy resource owner."));
    }
    record["waba_id"] = json!(waba);
    Ok(())
}
