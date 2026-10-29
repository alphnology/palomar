//! The server owns mutation order, clock access, shutdown guards, and lifecycle events.
use crate::{engine::EngineError, events::EventKind, state::AppState};
pub(crate) use palomar_domain::phone::{
    Command, ManagedPhone, PhoneView, Pin, ProfilePatch, Registration, Verification,
};

impl AppState {
    pub(crate) fn update_phone(&self, id: &str, command: Command) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            let phone = db
                .phone_settings
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown business phone number."))?;
            phone.apply(command, self.now())?;
            events.publish(EventKind::PhoneChanged(phone.view(id)));
            Ok(())
        })
    }
}
