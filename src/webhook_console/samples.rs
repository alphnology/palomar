//! Synthetic samples never create or modify domain resources.
use super::catalog::{VERSION, definition};
use crate::{
    engine::EngineError,
    model::Db,
    webhook::{Webhook, WebhookField},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestEvent {
    pub field: String,
    pub version: String,
    pub scenario: String,
}
impl TestEvent {
    pub fn valid(&self) -> bool {
        self.version == VERSION
            && definition(&self.field)
                .is_some_and(|field| field.scenarios.contains(&self.scenario.as_str()))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TestCommand {
    pub(super) field: String,
    version: String,
    scenario: String,
    pub(super) waba_id: String,
    phone_number_id: Option<String>,
}
impl TestCommand {
    pub(super) fn prepare(
        &self,
        db: &Db,
        id: String,
        timestamp: String,
        secret: &str,
    ) -> Result<Webhook, EngineError> {
        let test = TestEvent {
            field: self.field.clone(),
            version: self.version.clone(),
            scenario: self.scenario.clone(),
        };
        if !test.valid() || !db.wabas.contains_key(&self.waba_id) {
            return Err(EngineError::Invalid(
                "Choose an existing WABA and a supported field/version/test scenario.",
            ));
        }
        if self.phone_number_id.as_ref().is_some_and(|phone| {
            !db.phone_waba(phone)
                .is_ok_and(|owner| owner == self.waba_id)
        }) {
            return Err(EngineError::Invalid(
                "The selected phone must belong to the test WABA.",
            ));
        }
        let (field, value) = if self.field == "messages" {
            let phone = self.phone_number_id.as_ref().ok_or(EngineError::Missing(
                "Choose a business phone for message tests.",
            ))?;
            let mut value = json!({"messaging_product":"whatsapp", "metadata":crate::webhook::metadata(db,phone)});
            if self.scenario == "received" {
                value["contacts"] =
                    json!([{"profile":{"name":"Palomar test user"},"wa_id":"15551230001"}]);
                value["messages"] = json!([{"from":"15551230001","id":format!("wamid.test.{id}"),"timestamp":timestamp,"type":"text","text":{"body":"Hello from the Palomar webhook tester"}}]);
            } else {
                let mut status = json!({"id":format!("wamid.test.{id}"),"recipient_id":"15551230001","status":self.scenario,"timestamp":timestamp});
                if self.scenario == "failed" {
                    status["errors"] = json!([{"code":131_026,"title":"Message undeliverable","message":"Message undeliverable","error_data":{"details":"Synthetic test failure"}}]);
                }
                value["statuses"] = json!([status]);
            }
            (WebhookField::Messages, value)
        } else {
            let mut value = json!({"event":self.scenario.to_ascii_uppercase(),"message_template_id":900_000_000_000_001_u64,"message_template_name":"palomar_test_template","message_template_language":"en_US","message_template_category":"UTILITY","reason":"NONE"});
            if self.scenario == "rejected" {
                value["reason"] = json!("INCORRECT_CATEGORY");
            }
            (WebhookField::TemplateStatus, value)
        };
        let mut capture =
            Webhook::capture_field(id, timestamp, &self.waba_id, field, &value, secret)?;
        capture.test = Some(test);
        Ok(capture)
    }
}
