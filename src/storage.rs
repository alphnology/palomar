//! Persisted, bounded per-phone storage configuration. No snapshot/SSE schema changes
//! or remote storage effects; settings reads expose the configured region explicitly.

use crate::{engine::EngineError, state::AppState};
use palomar_domain::storage::Change;

impl AppState {
    pub(crate) fn configure_storage(&self, phone: &str, change: Change) -> Result<(), EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            let settings = db
                .phone_settings
                .get(phone)
                .ok_or(EngineError::Parameter("Unknown business phone number."))?;
            let region = change
                .for_registration(settings.registration())
                .map_err(|error| EngineError::Parameter(error.0))?;
            if let Some(region) = region {
                db.storage_configuration.insert(phone.into(), region);
            } else {
                db.storage_configuration.remove(phone);
            }
            Ok(())
        })
    }
}
