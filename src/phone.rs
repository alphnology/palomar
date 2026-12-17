//! The server owns mutation order, clock access, shutdown guards, and lifecycle events.
use serde_json::json;

use crate::{
    engine::EngineError,
    events::EventKind,
    state::AppState,
    webhook::{Webhook, WebhookField},
};
pub(crate) use palomar_domain::phone::{
    Command, ManagedPhone, NameStatus, PhoneView, Pin, ProfilePatch, Registration,
    SearchVisibility, Verification,
};

/// Rejection reasons Meta documents for `phone_number_name_update`.
pub(crate) const REJECTION_REASONS: &[&str] = &[
    "NAME_EMPLOYEE_ISSUE",
    "NAME_ENDCLIENT_NOTRELATED",
    "NAME_FORMAT_UNACCEPTABLE",
    "NAME_INDIVIDUAL_ISSUE",
    "NAME_NOT_CONSISTENT",
    "UNKNOWN",
];

/// The outcome of reviewing a requested display name.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NameDecision {
    Approved,
    Rejected(&'static str),
}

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

    /// Apply a Calling settings update, checking its voicemail announcement against
    /// this number's uploads in the same mutation.
    pub(crate) fn configure_calling(
        &self,
        id: &str,
        patch: palomar_domain::calling::CallingPatch,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if patch.is_noop() {
                return db.phone_settings.contains_key(id).then_some(()).ok_or(
                    EngineError::Invalid("Unknown business phone number."),
                );
            }
            self.expire_media(db, events);
            let phone = db
                .phone_settings
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown business phone number."))?;
            if let Some(media) = patch.announcement()
                && !db.media.get(&media.to_string()).is_some_and(|media| {
                    media.phone_number_id == id
                        && media.use_case == Some(crate::media::UseCase::CallVoicemailAnnouncement)
                })
            {
                return Err(EngineError::Parameter(
                    "voicemail announcement_media_id must be audio this number uploaded with use_case=call_voicemail_announcement.",
                ));
            }
            phone.apply(Command::ConfigureCalling(patch), self.now())?;
            events.publish(EventKind::PhoneChanged(phone.view(id)));
            Ok(())
        })
    }

    /// Settle a pending display name the way Meta's review does: an approval becomes the
    /// verified name, and either outcome sends a `phone_number_name_update` webhook.
    pub(crate) fn review_display_name(
        &self,
        id: &str,
        decision: NameDecision,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            let settings = db
                .phone_settings
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown business phone number."))?;
            let status = match decision {
                NameDecision::Approved => NameStatus::Approved,
                NameDecision::Rejected(_) => NameStatus::Declined,
            };
            settings.apply(Command::ReviewName(status), self.now())?;
            let name = settings
                .name_change()
                .map(|change| change.display_name.clone())
                .unwrap_or_default();
            let view = settings.view(id);
            let phone = db
                .phone_numbers
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown business phone number."))?;
            if matches!(decision, NameDecision::Approved) {
                phone.verified_name.clone_from(&name);
            }
            let phone = phone.clone();
            let (decision, reason) = match decision {
                NameDecision::Approved => ("APPROVED", None),
                NameDecision::Rejected(reason) => ("REJECTED", Some(reason)),
            };
            let value = json!({
                "display_phone_number": crate::webhook::metadata(db, id)["display_phone_number"],
                "decision": decision,
                "requested_verified_name": name,
                "rejection_reason": reason,
            });
            let webhook = Webhook::capture_field(
                self.resource_id("webhook"),
                self.now().to_string(),
                &phone.waba_id,
                WebhookField::NameUpdate,
                &value,
                self.inner.config.app_secret(),
            )?;
            events.publish(EventKind::PhoneChanged(view));
            events.publish(EventKind::PhoneNumberChanged(phone));
            self.record_webhook(db, events, webhook);
            Ok(())
        })
    }
}
