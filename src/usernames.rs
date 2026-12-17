//! Business username ownership is instance-wide; force transfers are restricted to
//! one business portfolio. Private per-phone history survives deletion and checkpoints.

use crate::{engine::EngineError, model::Db, state::AppState};
use palomar_domain::usernames::{Error, Name, State, Transfer};
use std::collections::BTreeSet;

pub(crate) fn valid(db: &Db, now: u64) -> bool {
    let mut names = BTreeSet::new();
    db.usernames.len() <= crate::business_numbers::MAX_PHONES
        && db.usernames.iter().all(|(phone, state)| {
            db.phone_settings.contains_key(phone)
                && state.valid(now)
                && state
                    .current()
                    .is_none_or(|name| names.insert(name.as_str()))
        })
}

impl AppState {
    pub(crate) fn set_username(
        &self,
        phone: &str,
        name: Name,
        transfer: Transfer,
    ) -> Result<(), EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            let registration = db
                .phone_settings
                .get(phone)
                .ok_or(EngineError::Parameter("Unknown business phone number."))?
                .registration();
            if registration != crate::phone::Registration::Registered {
                return Err(Error::NotRegistered.into());
            }
            let portfolio = db.bsuid_scope(db.phone_waba(phone)?);
            let holder = db
                .usernames
                .iter()
                .find(|(id, value)| id.as_str() != phone && value.current() == Some(&name))
                .map(|(id, _)| id.clone());
            if let Some(holder) = &holder {
                if portfolio != db.bsuid_scope(db.phone_waba(holder)?) {
                    return Err(Error::Unavailable.into());
                }
                if transfer != Transfer::Force {
                    return Err(Error::TransferRequired.into());
                }
            }
            // Validate the receiver's budget before removing the donor's current name.
            let mut next = db
                .usernames
                .get(phone)
                .cloned()
                .unwrap_or_else(State::default);
            next.assign(name, registration, self.now())?;
            if let Some(holder) = &holder
                && let Some(previous) = db.usernames.get_mut(holder)
            {
                previous.clear();
            }
            db.usernames.insert(phone.into(), next);
            Ok(())
        })
    }

    pub(crate) fn delete_username(&self, phone: &str) -> Result<bool, EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            db.phone_waba(phone)?;
            Ok(db.usernames.get_mut(phone).is_some_and(State::clear))
        })
    }
}
