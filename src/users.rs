//! Business-scoped user IDs for simulated users, derived on demand and never stored.
//!
//! BSUIDs are scoped to the WABA's business portfolio, so every WABA of one business
//! sees the same ID for a user. A WABA whose business is unknown scopes IDs to itself.

use palomar_domain::bsuid;

use crate::{engine::EngineError, model::Db};

impl Db {
    pub(crate) fn bsuid_scope<'a>(&'a self, waba_id: &'a str) -> &'a str {
        self.wabas
            .get(waba_id)
            .map(|waba| waba.business_id.as_str())
            .filter(|business| self.businesses.contains_key(*business))
            .unwrap_or(waba_id)
    }

    /// The user's BSUID as seen by `waba_id`; `None` only for numbers with no country,
    /// which session creation rejects but older checkpoints may still hold.
    pub(crate) fn user_id(&self, waba_id: &str, wa_id: &str) -> Option<String> {
        bsuid::derive(self.bsuid_scope(waba_id), wa_id).ok()
    }

    /// Resolve a BSUID to a phone number known in the WABA's portfolio. Any number
    /// Palomar has reported a BSUID for resolves: simulated users, blocked numbers
    /// (which need no simulated user), and retained message recipients.
    pub(crate) fn resolve_user(&self, waba_id: &str, value: &str) -> Result<String, EngineError> {
        if !bsuid::is_bsuid(value) {
            return Err(EngineError::Invalid(
                "Expected a business-scoped user ID such as US.13491208655302741918.",
            ));
        }
        self.sessions
            .keys()
            .chain(self.blocked_users.values().flatten())
            .chain(self.messages.iter().map(|message| &message.wa_id))
            .chain(
                self.contact_book
                    .get(self.bsuid_scope(waba_id))
                    .into_iter()
                    .flat_map(|book| book.values()),
            )
            .find(|wa_id| self.user_id(waba_id, wa_id).as_deref() == Some(value))
            .cloned()
            .ok_or(EngineError::Invalid(
                "No WhatsApp user has this business-scoped user ID in this business portfolio.",
            ))
    }
}

/// Reject simulated users whose number cannot carry a BSUID.
pub(crate) fn validate(wa_id: &str) -> Result<(), EngineError> {
    bsuid::validate(wa_id).map_err(Into::into)
}
