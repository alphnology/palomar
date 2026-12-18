//! Guide-shaped identity checks. Hashes are opaque simulator fixtures, not Signal keys.
//! Private settings/overrides persist outside live snapshots; Graph reads do not invent
//! an identity setting that Meta's read schema does not document.

use crate::{
    engine::EngineError,
    model::{Db, DeliveryError, DeliveryErrorData, Message},
    state::AppState,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    enabled: BTreeSet<String>,
    hashes: BTreeMap<String, String>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IdentityState")
            .field("enabled_phones", &self.enabled.len())
            .field("overridden_users", &self.hashes.len())
            .finish()
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    pub enable_identity_key_check: bool,
}

pub(crate) fn valid_hash(hash: &str) -> bool {
    !hash.is_empty()
        && hash.len() <= 1024
        && !hash.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

pub(crate) fn hash(db: &Db, user: &str) -> String {
    db.identity.hashes.get(user).cloned().unwrap_or_else(|| {
        STANDARD.encode(Sha256::digest(format!("palomar-identity-fixture:{user}")))
    })
}

pub(crate) fn webhook_hash(db: &Db, phone: &str, user: &str) -> Option<String> {
    (db.identity.enabled.contains(phone) && db.sessions.contains_key(user)).then(|| hash(db, user))
}

pub(crate) fn mismatch(db: &Db, message: &Message) -> Option<DeliveryError> {
    if db.sessions.contains_key(&message.wa_id)
        && db.identity.enabled.contains(&message.phone_number_id)
        && message
            .recipient_identity_key_hash
            .as_ref()
            .is_some_and(|expected| *expected != hash(db, &message.wa_id))
    {
        Some(DeliveryError {
            code: 137_000,
            title: "Recipient identity mismatch".into(),
            message: "Recipient identity mismatch".into(),
            error_data: DeliveryErrorData { details: "The supplied recipient identity hash does not match the simulated user's current identity.".into() },
        })
    } else {
        None
    }
}

pub(crate) fn valid(db: &Db) -> bool {
    db.identity
        .enabled
        .iter()
        .all(|phone| db.phone_numbers.contains_key(phone))
        && db
            .identity
            .hashes
            .iter()
            .all(|(user, hash)| db.sessions.contains_key(user) && valid_hash(hash))
        && db.messages.iter().all(|message| {
            message
                .recipient_identity_key_hash
                .as_deref()
                .is_none_or(valid_hash)
        })
}

pub(crate) fn forget(db: &mut Db, user: &str) {
    db.identity.hashes.remove(user);
}

impl AppState {
    pub(crate) fn configure_identity(
        &self,
        phone: &str,
        change: Change,
    ) -> Result<(), EngineError> {
        self.mutate(|db, _events| {
            self.ensure_running()?;
            if !db.phone_numbers.contains_key(phone) {
                return Err(EngineError::Invalid("Unknown business phone number."));
            }
            if change.enable_identity_key_check {
                db.identity.enabled.insert(phone.into());
            } else {
                db.identity.enabled.remove(phone);
            }
            Ok(())
        })
    }

    pub(crate) fn set_identity_hash(&self, user: &str, value: &str) -> Result<(), EngineError> {
        if !valid_hash(value) {
            return Err(EngineError::Parameter(
                "Identity fixture hashes must be nonempty, at most 1024 bytes and contain no whitespace or control characters.",
            ));
        }
        self.mutate(|db, _events| {
            self.ensure_running()?;
            if !db.sessions.contains_key(user) {
                return Err(EngineError::Invalid("Unknown simulated session."));
            }
            db.identity.hashes.insert(user.into(), value.into());
            Ok(())
        })
    }
}
