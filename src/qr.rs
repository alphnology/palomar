//! QR records use Meta's code and link formats. PNG/SVG images encode the saved
//! deep link; the portal opens a code in the simulator from the code itself.

pub(crate) mod images;

use crate::{engine::EngineError, events::EventKind, state::AppState};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Meta's click-to-chat link for a QR code.
pub(crate) fn deep_link(code: &str) -> String {
    format!("https://wa.me/message/{code}")
}

/// A 14-character uppercase alphanumeric code, like Meta's, derived from a unique seed so
/// runs stay deterministic.
fn code_from(seed: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    Sha256::digest(seed.as_bytes())
        .iter()
        .take(14)
        .map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()]))
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct QrCode {
    pub code: String,
    pub phone_number_id: String,
    pub prefilled_message: String,
    pub deep_link_url: String,
    /// Allocation order: lists show newest first, and checkpoints guard the ID counter
    /// with it. Codes saved before this field existed carry their sequence in the code.
    #[serde(default)]
    pub sequence: u64,
}

impl QrCode {
    pub(crate) fn sequence(&self) -> u64 {
        if self.sequence > 0 {
            return self.sequence;
        }
        self.code
            .strip_prefix("qr.palomar.")
            .and_then(|hex| u64::from_str_radix(hex, 16).ok())
            .unwrap_or(0)
    }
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
            let (code, sequence) = if let Some(code) = code {
                let Some(existing) = db
                    .qr_codes
                    .get(code)
                    .filter(|qr| qr.phone_number_id == phone)
                else {
                    return Err(EngineError::Invalid(
                        "Unknown QR code for this phone number.",
                    ));
                };
                (code.to_owned(), existing.sequence())
            } else {
                if db.qr_codes.len() >= 64 {
                    return Err(EngineError::Capacity(
                        "QR code limit reached; delete codes or reset state.",
                    ));
                }
                loop {
                    let seed = self.resource_id("qr.palomar");
                    let code = code_from(&seed);
                    if !db.qr_codes.contains_key(&code) {
                        let sequence = seed
                            .rsplit('.')
                            .next()
                            .and_then(|hex| u64::from_str_radix(hex, 16).ok())
                            .unwrap_or_default();
                        break (code, sequence);
                    }
                }
            };
            let qr = QrCode {
                deep_link_url: deep_link(&code),
                code: code.clone(),
                phone_number_id: phone.into(),
                prefilled_message: text.into(),
                sequence,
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

#[cfg(test)]
mod tests {
    use super::{QrCode, code_from, deep_link};

    #[test]
    fn codes_saved_before_sequences_recover_theirs_from_the_code() {
        let qr = |code: &str, sequence| QrCode {
            code: code.into(),
            phone_number_id: "1".into(),
            prefilled_message: String::new(),
            deep_link_url: deep_link(code),
            sequence,
        };
        assert_eq!(qr("qr.palomar.000000000000002a", 0).sequence(), 42);
        assert_eq!(qr("ABCDEF01234567", 7).sequence(), 7);
        // A Meta-shaped code is never read as a hex allocation counter.
        assert_eq!(qr("ABCDEF01234567", 0).sequence(), 0);
    }

    #[test]
    fn codes_match_meta_format_and_links_use_wa_me() {
        let code = code_from("qr.palomar.0000000000000001");
        assert_eq!(code.len(), 14);
        assert!(
            code.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        );
        assert_eq!(code, code_from("qr.palomar.0000000000000001"));
        assert_ne!(code, code_from("qr.palomar.0000000000000002"));
        assert_eq!(deep_link(&code), format!("https://wa.me/message/{code}"));
    }
}
