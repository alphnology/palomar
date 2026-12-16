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

/// A validated new business number: digits only, and a trimmed display name.
pub(crate) struct NewPhone {
    pub waba: String,
    pub number: String,
    pub name: String,
    pub origin: Origin,
}

/// Who adds the number, which decides its starting verification.
#[derive(Clone, Copy)]
pub(crate) enum Origin {
    /// The local control route: a verified number, ready to register.
    Control,
    /// `POST /{waba}/phone_numbers`: unverified until a code is verified, as Meta's guide says.
    Graph,
}

impl NewPhone {
    /// The control route's fields: `waba_id` (default: the seeded WABA),
    /// `display_phone_number` and `verified_name`.
    pub(crate) fn from_control(params: &Params) -> Result<Self, EngineError> {
        Ok(Self {
            waba: params
                .string("waba_id")?
                .unwrap_or(crate::model::WABA_ID)
                .into(),
            number: wa_id(params.required("display_phone_number")?)?.into(),
            name: business_name(params.required("verified_name")?)?,
            origin: Origin::Control,
        })
    }
}

/// Palomar's own limit: Meta documents none for a new number's name.
pub(crate) fn business_name(name: &str) -> Result<String, EngineError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(EngineError::Invalid(
            "Business names require 1 to 100 characters without control characters.",
        ));
    }
    Ok(name.into())
}

impl AppState {
    pub(crate) fn create_phone(&self, new: NewPhone) -> Result<PhoneNumber, EngineError> {
        let NewPhone {
            waba,
            number,
            name,
            origin,
        } = new;
        let waba = waba.as_str();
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
                verified_name: name,
            };
            let settings = match origin {
                Origin::Control => ManagedPhone::unregistered(),
                Origin::Graph => ManagedPhone::unverified(),
            };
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
