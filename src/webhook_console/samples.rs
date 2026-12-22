//! Synthetic samples never create or modify domain resources.
use super::catalog::{VERSION, definition};
use crate::{
    call_webhooks::{Caller, business_connect, call_status, terminate, user_connect},
    engine::EngineError,
    model::Db,
    webhook::{Webhook, WebhookField},
};
use palomar_domain::calls::{Direction, Ending};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod account_alert;
mod account_review;
mod coexistence_contacts;
mod coexistence_echo;
mod coexistence_history;
mod template_category;
mod template_components;
mod template_quality;

const TEST_USER: &str = "15551230001";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestEvent {
    pub field: String,
    pub version: String,
    pub scenario: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_number_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_id: Option<String>,
}
impl TestEvent {
    pub fn valid(&self) -> bool {
        (!matches!(
            self.field.as_str(),
            "phone_number_quality_update"
                | "user_preferences"
                | "smb_message_echoes"
                | "smb_app_state_sync"
                | "history"
        ) || self
            .phone_number_id
            .as_ref()
            .is_some_and(|id| !id.is_empty()))
            && (self.field != "flows" || self.flow_id.as_ref().is_some_and(|id| !id.is_empty()))
            && WebhookField::parse(&self.field).is_some()
            && self.version == VERSION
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
    flow_id: Option<String>,
}
impl TestCommand {
    fn message_value(&self, db: &Db, id: &str, timestamp: &str) -> Result<Value, EngineError> {
        let phone = self.phone_number_id.as_ref().ok_or(EngineError::Missing(
            "Choose a business phone for message tests.",
        ))?;
        let mut value =
            json!({"messaging_product":"whatsapp", "metadata":crate::webhook::metadata(db,phone)});
        // Same BSUID rules as live webhooks: a failed status to a phone number
        // carries neither contacts nor recipient_user_id.
        let user_id = db.user_id(&self.waba_id, TEST_USER);
        let contacts =
            json!([{"profile":{"name":"Palomar test user"},"wa_id":TEST_USER,"user_id":user_id}]);
        if matches!(
            self.scenario.as_str(),
            "user_changed_number" | "user_changed_user_id"
        ) {
            let current =
                palomar_domain::bsuid::derive(db.bsuid_scope(&self.waba_id), "15551239999")?;
            let notice = if self.scenario == "user_changed_number" {
                palomar_domain::user_changes::Notice::number(
                    TEST_USER,
                    "15551239999",
                    "Palomar test user",
                    user_id.as_deref(),
                    Some(&current),
                )?
            } else {
                palomar_domain::user_changes::Notice::user_id(user_id.as_deref(), &current)?
            };
            let mut message = serde_json::to_value(notice)
                .map_err(|_| EngineError::Internal("System notice serialization failed."))?;
            message["id"] = json!(format!("wamid.test.{id}"));
            message["timestamp"] = json!(timestamp);
            message["type"] = json!("system");
            value["messages"] = json!([message]);
        } else if self.scenario == "received" {
            value["contacts"] = contacts;
            value["messages"] = json!([{"from":TEST_USER,"from_user_id":user_id,"id":format!("wamid.test.{id}"),"timestamp":timestamp,"type":"text","text":{"body":"Hello from the Palomar webhook tester"}}]);
        } else if self.scenario == "call_permission_reply" {
            // The user allows calls for 7 days in answer to a request.
            let expires =
                seconds(timestamp)? + palomar_domain::call_permissions::PERMISSION_SECONDS;
            value["contacts"] = contacts;
            value["messages"] = json!([{"from":TEST_USER,"from_user_id":user_id,"id":format!("wamid.test.{id}"),"timestamp":timestamp,"type":"interactive",
                        "context":{"from":metadata_number(db, phone),"id":"wamid.test.call_permission_request"},
                        "interactive":{"type":"call_permission_reply","call_permission_reply":{"response":"accept","is_permanent":false,"expiration_timestamp":expires.to_string(),"response_source":"user_action"}}}]);
        } else {
            let mut status = json!({"id":format!("wamid.test.{id}"),"recipient_id":TEST_USER,"status":self.scenario,"timestamp":timestamp});
            if self.scenario == "failed" {
                status["errors"] = json!([{"code":131_026,"title":"Message undeliverable","message":"Message undeliverable","error_data":{"details":"Synthetic test failure"}}]);
            } else {
                status["recipient_user_id"] = json!(user_id);
                value["contacts"] = contacts;
            }
            value["statuses"] = json!([status]);
        }
        Ok(value)
    }
    /// The chosen phone and Flow must belong to the test WABA.
    fn check_owners(&self, db: &Db, flow: Option<&str>) -> Result<(), EngineError> {
        if self.phone_number_id.as_ref().is_some_and(|phone| {
            !db.phone_waba(phone)
                .is_ok_and(|owner| owner == self.waba_id)
        }) {
            return Err(EngineError::Invalid(
                "The selected phone must belong to the test WABA.",
            ));
        }
        if flow.is_some_and(|flow| {
            db.flows
                .get(flow)
                .is_none_or(|flow| flow.metadata.waba_id != self.waba_id)
        }) {
            return Err(EngineError::Invalid(
                "The selected Flow must belong to the test WABA.",
            ));
        }
        Ok(())
    }
    fn preference_value(&self, db: &Db, timestamp: &str) -> Result<Value, EngineError> {
        use palomar_domain::marketing_preferences::{Identity, Preference, Record};
        let phone = self.phone_number_id.as_ref().ok_or(EngineError::Missing(
            "Choose a business phone for preference notification tests.",
        ))?;
        let preference = match self.scenario.as_str() {
            "stop" => Preference::Stop,
            "resume" => Preference::Resume,
            _ => {
                return Err(EngineError::Invalid(
                    "Unsupported preference test scenario.",
                ));
            }
        };
        let user_id = db.user_id(&self.waba_id, TEST_USER);
        let record = Record::new(preference, seconds(timestamp)?);
        let notification = record
            .notification(Identity {
                wa_id: Some(TEST_USER),
                user_id: user_id.as_deref(),
                parent_user_id: None,
            })
            .map_err(|_| EngineError::Internal("Preference test identity is invalid."))?;
        let mut contact = json!({"profile":{"name":"Palomar test user"}, "wa_id":TEST_USER});
        if let Some(user_id) = &user_id {
            contact["user_id"] = json!(user_id);
        }
        Ok(
            json!({"messaging_product":"whatsapp", "metadata":crate::webhook::metadata(db,phone),
                    "contacts":[contact], "user_preferences":[notification]}),
        )
    }
    fn coexistence_value(
        &self,
        db: &Db,
        field: WebhookField,
        id: &str,
        timestamp: &str,
    ) -> Result<Value, EngineError> {
        let phone = self.phone_number_id.as_deref().ok_or(EngineError::Missing(
            "Choose a business phone for Coexistence samples.",
        ))?;
        let builder = match field {
            WebhookField::SmbEcho => coexistence_echo::value,
            WebhookField::SmbStateSync => coexistence_contacts::value,
            WebhookField::History => coexistence_history::value,
            _ => {
                return Err(EngineError::Invalid(
                    "Unsupported Coexistence sample field.",
                ));
            }
        };
        builder(db, &self.waba_id, phone, &self.scenario, id, timestamp)
    }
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
            phone_number_id: (matches!(
                self.field.as_str(),
                "phone_number_quality_update"
                    | "user_preferences"
                    | "smb_message_echoes"
                    | "smb_app_state_sync"
                    | "history"
            ))
            .then(|| self.phone_number_id.clone())
            .flatten(),
            flow_id: (self.field == "flows")
                .then(|| self.flow_id.clone())
                .flatten(),
        };
        if !test.valid() || !db.wabas.contains_key(&self.waba_id) {
            return Err(EngineError::Invalid(
                "Choose an existing WABA and a supported field/version/test scenario.",
            ));
        }
        self.check_owners(db, test.flow_id.as_deref())?;
        let field = WebhookField::parse(&self.field).ok_or(EngineError::Invalid(
            "This webhook field has no verified payload builder yet.",
        ))?;
        let value = match field {
            WebhookField::Messages => self.message_value(db, &id, &timestamp)?,
            WebhookField::SmbEcho | WebhookField::SmbStateSync | WebhookField::History => {
                self.coexistence_value(db, field, &id, &timestamp)?
            }
            WebhookField::TemplateComponents => template_components::value(&self.scenario)?,
            WebhookField::TemplateQuality => template_quality::value(&self.scenario)?,
            WebhookField::TemplateCategory => template_category::value(&self.scenario, &timestamp)?,
            WebhookField::UserPreferences => self.preference_value(db, &timestamp)?,
            WebhookField::AccountReview => account_review::value(&self.scenario)?,
            WebhookField::AccountAlert => account_alert::value(db, &self.waba_id, &self.scenario)?,
            WebhookField::AccountUpdate => match self.scenario.as_str() {
                "account_restriction" => {
                    json!({"event":"ACCOUNT_RESTRICTION","restriction_info":[{"restriction_type":"RESTRICTED_BIZ_INITIATED_MESSAGING","expiration":timestamp.parse::<u64>().map_err(|_| EngineError::Internal("Webhook timestamp is invalid."))?}]})
                }
                "account_violation" => {
                    json!({"event":"ACCOUNT_VIOLATION","violation_info":{"violation_type":"ADULT"}})
                }
                "account_deleted" => json!({"event":"ACCOUNT_DELETED"}),
                _ => return Err(EngineError::Invalid("Unsupported account test scenario.")),
            },
            WebhookField::PhoneQuality => {
                let phone = self.phone_number_id.as_ref().ok_or(EngineError::Missing(
                    "Choose a business phone for phone-quality tests.",
                ))?;
                // v26 uses the replacement field documented in the parameter table;
                // the saved page's legacy current_limit example is deprecated.
                let limit = match self.scenario.as_str() {
                    "onboarding" => "TIER_NOT_SET",
                    "throughput_upgrade" => "TIER_UNLIMITED",
                    _ => {
                        return Err(EngineError::Invalid(
                            "Unsupported phone-quality test scenario.",
                        ));
                    }
                };
                json!({"display_phone_number":crate::webhook::metadata(db,phone)["display_phone_number"],
                    "event":self.scenario.to_ascii_uppercase(),
                    "max_daily_conversations_per_business":limit})
            }
            WebhookField::NameUpdate => {
                return Err(EngineError::Invalid(
                    "Name updates come from reviewing a requested display name.",
                ));
            }
            WebhookField::Calls => self.call_value(db, &id, &timestamp)?,
            WebhookField::Flows => {
                flow_alert(&self.scenario, test.flow_id.as_deref().unwrap_or_default())?
            }
            WebhookField::TemplateStatus => {
                let mut value = json!({"event":self.scenario.to_ascii_uppercase(),"message_template_id":900_000_000_000_001_u64,"message_template_name":"palomar_test_template","message_template_language":"en_US","message_template_category":"UTILITY","reason":"NONE"});
                if self.scenario == "rejected" {
                    value["reason"] = json!("INCORRECT_CATEGORY");
                }
                value
            }
        };
        let mut capture =
            Webhook::capture_field(id, timestamp, &self.waba_id, field, &value, secret)?;
        capture.test = Some(test);
        Ok(capture)
    }

    /// Call events with the test user: a user-initiated call (`connect` with the SDP
    /// offer, `terminate`), or a business-initiated one (`connect` with the user's SDP
    /// answer, then the `RINGING`, `ACCEPTED` or `REJECTED` status).
    fn call_value(&self, db: &Db, id: &str, timestamp: &str) -> Result<Value, EngineError> {
        let phone = self.phone_number_id.as_ref().ok_or(EngineError::Missing(
            "Choose a business phone for call tests.",
        ))?;
        let caller = Caller {
            wa_id: TEST_USER,
            name: "Palomar test user",
        };
        let call_id = format!("wacid.test.{id}");
        match self.scenario.as_str() {
            "connect" => Ok(user_connect(
                db,
                &self.waba_id,
                phone,
                &caller,
                (&call_id, None),
                timestamp,
            )),
            "terminate" => {
                let ending = Ending {
                    timestamp: seconds(timestamp)?,
                    answered: None,
                    biz_opaque_callback_data: None,
                    cta_payload: None,
                };
                Ok(terminate(
                    db,
                    &self.waba_id,
                    phone,
                    &caller,
                    (&call_id, Direction::UserInitiated),
                    &ending,
                ))
            }
            "business_connect" => Ok(business_connect(
                db,
                &self.waba_id,
                phone,
                &caller,
                &call_id,
                seconds(timestamp)?,
                None,
            )),
            status @ ("ringing" | "accepted" | "rejected") => Ok(call_status(
                db,
                &self.waba_id,
                phone,
                (&call_id, TEST_USER),
                &status.to_ascii_uppercase(),
                seconds(timestamp)?,
                None,
            )),
            _ => Err(EngineError::Invalid("Unsupported call test scenario.")),
        }
    }
}

fn seconds(timestamp: &str) -> Result<u64, EngineError> {
    timestamp
        .parse()
        .map_err(|_| EngineError::Internal("Webhook timestamp is invalid."))
}

/// The business display number a reply's context names as its sender.
fn metadata_number(db: &Db, phone: &str) -> Value {
    crate::webhook::metadata(db, phone)["display_phone_number"].clone()
}

/// Meta's documented example for each Flow endpoint, client and version alert, with the
/// chosen Flow's ID. Palomar measures none of these, so they exist only as samples.
fn flow_alert(scenario: &str, flow_id: &str) -> Result<Value, EngineError> {
    const WARNING: &str = "Your current Flow version will freeze in 21 days. You won't be able to send the Flow after it expires. Please migrate to the recommended version as soon as possible. /documentation/business-messaging/whatsapp/flows/changelogs#currently-supported-versions";
    Ok(match scenario {
        "client_error_rate" => json!({"event":"CLIENT_ERROR_RATE",
            "message":"The flow client request error rate has reached the 5% threshold in the last 60 minutes. A higher error rate will make it harder for users to complete the flow, resulting in drop-offs.",
            "flow_id":flow_id,"error_rate":14.28,"threshold":10,"alert_state":"ACTIVATED",
            "errors":[{"error_type":"INVALID_SCREEN_TRANSITION","error_rate":66.66,"error_count":2},
                {"error_type":"PUBLIC_KEY_MISSING","error_rate":33.33,"error_count":1}]}),
        "endpoint_error_rate" => json!({"event":"ENDPOINT_ERROR_RATE",
            "message":"The flow endpoint request error rate has reached the 10% threshold in the last 30 minutes. A higher error rate will make it harder for users to complete the flow, resulting in drop-offs.",
            "flow_id":flow_id,"error_rate":14.28,"threshold":10,"alert_state":"ACTIVATED",
            "errors":[{"error_type":"CAPABILITY_ERROR","error_rate":66.66,"error_count":2},
                {"error_type":"TIMEOUT","error_rate":33.33,"error_count":1}]}),
        "endpoint_latency" => json!({"event":"ENDPOINT_LATENCY",
            "message":"Flow endpoint latency has reached the p90 threshold in the last 30 minutes. High latency will increase the loading time between screens in the flow, impacting user experience.",
            "flow_id":flow_id,"p90_latency":8000,"p50_latency":500,"requests_count":34,"threshold":7000,"alert_state":"ACTIVATED"}),
        "endpoint_availability" => json!({"event":"ENDPOINT_AVAILABILITY",
            "message":"The flow endpoint availability has breached the 90% threshold in the last 10 minutes. Users will be unable to open or use the flow.",
            "flow_id":flow_id,"alert_state":"ACTIVATED","availability":75,"threshold":90}),
        "version_expiry_warning" => {
            json!({"event":"FLOW_VERSION_EXPIRY_WARNING","warning":WARNING,"flow_id":flow_id})
        }
        _ => return Err(EngineError::Invalid("Unsupported Flow test scenario.")),
    })
}
