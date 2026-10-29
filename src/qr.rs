//! QR records provide local simulator links; image rendering remains explicitly unsupported.

use crate::{engine::EngineError, events::EventKind, state::AppState};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct QrCode {
    pub code: String,
    pub phone_number_id: String,
    pub prefilled_message: String,
    pub deep_link_url: String,
}

impl AppState {
    pub(crate) fn save_qr(
        &self,
        phone: &str,
        code: Option<&str>,
        text: &str,
    ) -> Result<QrCode, EngineError> {
        if text.chars().count() > 140
            || text
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        {
            return Err(EngineError::Invalid(
                "prefilled_message must contain at most 140 characters without control characters.",
            ));
        }
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if !db.phone_numbers.contains_key(phone) {
                return Err(EngineError::Invalid("Unknown business phone number."));
            }
            let code = if let Some(code) = code {
                if db
                    .qr_codes
                    .get(code)
                    .is_none_or(|qr| qr.phone_number_id != phone)
                {
                    return Err(EngineError::Invalid(
                        "Unknown QR code for this phone number.",
                    ));
                }
                code.to_owned()
            } else {
                if db.qr_codes.len() >= 64 {
                    return Err(EngineError::Capacity(
                        "QR code limit reached; delete codes or reset state.",
                    ));
                }
                self.resource_id("qr.palomar")
            };
            let mut link =
                reqwest::Url::parse(&format!("{}/simulator", self.inner.config.base_url()))
                    .map_err(|_| EngineError::Invalid("Could not build a local simulator URL."))?;
            link.query_pairs_mut().append_pair("qr", &code);
            let qr = QrCode {
                code: code.clone(),
                phone_number_id: phone.into(),
                prefilled_message: text.into(),
                deep_link_url: link.into(),
            };
            db.qr_codes.insert(code, qr.clone());
            events.publish(EventKind::QrChanged(qr.clone()));
            Ok(qr)
        })
    }

    pub(crate) fn delete_qr(&self, phone: &str, code: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if db
                .qr_codes
                .get(code)
                .is_none_or(|qr| qr.phone_number_id != phone)
            {
                return Err(EngineError::Invalid(
                    "Unknown QR code for this phone number.",
                ));
            }
            db.qr_codes.remove(code);
            events.publish(EventKind::QrDeleted(code.into()));
            Ok(())
        })
    }
}
