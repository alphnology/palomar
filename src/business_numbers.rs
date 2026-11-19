//! Local business-number provisioning creates isolated phone resources atomically.

use crate::{
    engine::EngineError,
    events::EventKind,
    model::PhoneNumber,
    params::{Params, wa_id},
    phone::ManagedPhone,
    state::AppState,
};
use std::collections::BTreeSet;

/// Business numbers an instance holds, including the seeded one.
pub(crate) const MAX_PHONES: usize = 1024;

impl AppState {
    pub(crate) fn create_phone(&self, params: &Params) -> Result<PhoneNumber, EngineError> {
        let waba = params.string("waba_id")?.unwrap_or(crate::model::WABA_ID);
        let number = wa_id(params.required("display_phone_number")?)?;
        let name = params.required("verified_name")?.trim();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err(EngineError::Invalid(
                "Business names require 1 to 100 characters without control characters.",
            ));
        }
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown owning WABA."));
            }
            if db.phone_numbers.len() >= MAX_PHONES {
                return Err(EngineError::Capacity(
                    "Business-number limit reached (1024).",
                ));
            }
            if db.phone_numbers.values().any(|phone| {
                phone
                    .display_number
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
                    == number
            }) {
                return Err(EngineError::Invalid("This business number already exists."));
            }
            let phone = PhoneNumber {
                waba_id: waba.into(),
                id: self.numeric_id()?,
                display_number: format!("+{number}"),
                verified_name: name.into(),
            };
            let settings = ManagedPhone::unregistered();
            let view = settings.view(&phone.id);
            db.blocked_users.insert(phone.id.clone(), BTreeSet::new());
            db.phone_settings.insert(phone.id.clone(), settings);
            db.phone_numbers.insert(phone.id.clone(), phone.clone());
            events.publish(EventKind::PhoneCreated {
                phone: phone.clone(),
                settings: view,
            });
            Ok(phone)
        })
    }
}
