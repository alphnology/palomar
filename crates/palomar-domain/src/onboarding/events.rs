//! Documented browser session notifications. Local fixture validation is not a native error contract.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CancelStep {
    AssetSelection,
    AssetCreation,
    PhoneNumberSetup,
    PhoneNumberVerification,
    BusinessAccountSelection,
    WabaPhoneProfilePicker,
    WhatsappBusinessProfileSetup,
    Save,
    #[serde(rename = "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_CREATION")]
    AppPhoneCreation,
    #[serde(rename = "WHATSAPP_BUSINESS_APP_ONBOARDING_QR_CODE")]
    AppQrCode,
    #[serde(rename = "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_VERIFICATION")]
    AppPhoneVerification,
    #[serde(rename = "WHATSAPP_BUSINESS_APP_ONBOARDING_ACCOUNT_VERIFICATION")]
    AppAccountVerification,
}
impl CancelStep {
    /// `PERMISSIONS` is explicitly documented as never emitted.
    #[must_use]
    pub fn requested(value: &str) -> Option<Self> {
        Some(match value {
            "ASSET_SELECTION" => Self::AssetSelection,
            "ASSET_CREATION" => Self::AssetCreation,
            "PHONE_NUMBER_SETUP" => Self::PhoneNumberSetup,
            "PHONE_NUMBER_VERIFICATION" => Self::PhoneNumberVerification,
            "BUSINESS_ACCOUNT_SELECTION" => Self::BusinessAccountSelection,
            "WABA_PHONE_PROFILE_PICKER" => Self::WabaPhoneProfilePicker,
            "WHATSAPP_BUSINESS_PROFILE_SETUP" => Self::WhatsappBusinessProfileSetup,
            "SAVE" => Self::Save,
            "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_CREATION" => Self::AppPhoneCreation,
            "WHATSAPP_BUSINESS_APP_ONBOARDING_QR_CODE" => Self::AppQrCode,
            "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_VERIFICATION" => Self::AppPhoneVerification,
            "WHATSAPP_BUSINESS_APP_ONBOARDING_ACCOUNT_VERIFICATION" => Self::AppAccountVerification,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Completion {
    FinishButton,
    CloseFinalScreen,
}
impl Completion {
    /// Both produce FINISH session info; only the button also returns an exchangeable code.
    #[must_use]
    pub const fn authorization_code_expected(self) -> bool {
        matches!(self, Self::FinishButton)
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct CancelEvent {
    data: CancelData,
    #[serde(rename = "type")]
    kind: &'static str,
    event: &'static str,
}
#[derive(Clone, Debug, Serialize)]
struct CancelData {
    current_step: CancelStep,
}
impl CancelEvent {
    #[must_use]
    pub const fn new(step: CancelStep) -> Self {
        Self {
            data: CancelData { current_step: step },
            kind: "WA_EMBEDDED_SIGNUP",
            event: "CANCEL",
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct ReportedErrorEvent {
    data: ReportedErrorData,
    #[serde(rename = "type")]
    kind: &'static str,
    event: &'static str,
}
#[derive(Clone, Debug, Serialize)]
struct ReportedErrorData {
    error_message: String,
    error_code: u32,
    session_id: String,
    timestamp: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "Invalid local reported-error fixture: use bounded text, a positive integer code, an opaque session ID and string milliseconds."
)]
pub struct InvalidFixture;
impl ReportedErrorEvent {
    /// Error text/code are supplied by a synthetic fixture, not inferred from account state.
    /// The event reports a user's error report; it does not imply flow abandonment.
    /// # Errors
    /// Rejects empty/oversized local fixture values and invalid timestamp representation.
    pub fn new(
        error_message: String,
        error_code: u32,
        session_id: String,
        timestamp: String,
    ) -> Result<Self, InvalidFixture> {
        if error_message.trim().is_empty()
            || error_message.len() > 2048
            || error_code == 0
            || !super::identifier(&session_id)
            || timestamp.is_empty()
            || timestamp.len() > 20
            || !timestamp.bytes().all(|b| b.is_ascii_digit())
            || timestamp.parse::<u64>().is_err()
        {
            return Err(InvalidFixture);
        }
        Ok(Self {
            data: ReportedErrorData {
                error_message,
                error_code,
                session_id,
                timestamp,
            },
            kind: "WA_EMBEDDED_SIGNUP",
            event: "ERROR",
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};
    #[test]
    fn cancellation_is_exact_and_unemitted_permissions_is_refused() {
        assert_eq!(
            to_value(CancelEvent::new(CancelStep::AssetSelection)).unwrap(),
            json!({
                "data":{"current_step":"ASSET_SELECTION"}, "type":"WA_EMBEDDED_SIGNUP", "event":"CANCEL"
            })
        );
        assert!(CancelStep::requested("PERMISSIONS").is_none());
        assert!(CancelStep::requested("FINISH").is_none());
        assert!(CancelStep::requested("unknown").is_none());
    }
    #[test]
    fn every_documented_step_preserves_its_exact_spelling() {
        for step in [
            "ASSET_SELECTION",
            "ASSET_CREATION",
            "PHONE_NUMBER_SETUP",
            "PHONE_NUMBER_VERIFICATION",
            "BUSINESS_ACCOUNT_SELECTION",
            "WABA_PHONE_PROFILE_PICKER",
            "WHATSAPP_BUSINESS_PROFILE_SETUP",
            "SAVE",
            "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_CREATION",
            "WHATSAPP_BUSINESS_APP_ONBOARDING_QR_CODE",
            "WHATSAPP_BUSINESS_APP_ONBOARDING_PHONE_VERIFICATION",
            "WHATSAPP_BUSINESS_APP_ONBOARDING_ACCOUNT_VERIFICATION",
        ] {
            assert_eq!(
                to_value(CancelStep::requested(step).unwrap()).unwrap(),
                step
            );
        }
    }
    #[test]
    fn reports_preserve_string_milliseconds_numeric_codes_and_unicode_text() {
        let event = ReportedErrorEvent::new(
            "Synthetic fixture: café ☕".into(),
            524_126,
            "f34b51dab5e0498".into(),
            "1746041036123".into(),
        )
        .unwrap();
        assert_eq!(
            to_value(event).unwrap(),
            json!({"data": {
            "error_message":"Synthetic fixture: café ☕", "error_code":524_126,
            "session_id":"f34b51dab5e0498", "timestamp":"1746041036123"
        }, "type":"WA_EMBEDDED_SIGNUP", "event":"ERROR"})
        );
    }
    #[test]
    fn invalid_local_reports_are_refused_and_final_close_is_not_cancel() {
        for time in ["", "1.5", "-1", " 1000", "18446744073709551616"] {
            assert!(
                ReportedErrorEvent::new("Synthetic error".into(), 1, "session".into(), time.into())
                    .is_err()
            );
        }
        assert!(ReportedErrorEvent::new(" ".into(), 1, "session".into(), "1000".into()).is_err());
        assert!(
            ReportedErrorEvent::new("x".repeat(2049), 1, "session".into(), "1000".into()).is_err()
        );
        assert!(
            ReportedErrorEvent::new("error".into(), 0, "session".into(), "1000".into()).is_err()
        );
        assert!(ReportedErrorEvent::new("error".into(), 1, " ".into(), "1000".into()).is_err());
        assert!(Completion::FinishButton.authorization_code_expected());
        assert!(!Completion::CloseFinalScreen.authorization_code_expected());
    }
}
