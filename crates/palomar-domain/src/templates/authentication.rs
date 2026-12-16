//! Copy-code authentication templates: Meta's preset text plus two options. Meta shows
//! the preset strings for `en_US` and `es_ES` only, so other languages use the English
//! text; that fallback is Palomar's.

use serde::{Deserialize, Serialize};

/// The options an authentication template stores; the text itself is preset.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Authentication {
    #[serde(default)]
    pub add_security_recommendation: bool,
    /// 1 to 90 minutes; absent means no expiration footer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_expiration_minutes: Option<u8>,
    /// The copy code label; absent means the localized default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_text: Option<String>,
}

/// Meta's copy code label limit.
pub const BUTTON_TEXT_LIMIT: usize = 25;
/// Meta's one-time password limit when sending.
pub const CODE_LIMIT: usize = 15;
/// The payload of the "I didn't request a code" button's webhook.
pub const DID_NOT_REQUEST_PAYLOAD: &str = "DID_NOT_REQUEST_CODE";
pub const DID_NOT_REQUEST_TEXT: &str = "I didn't request a code";

/// Preset strings in one language, as Meta's template previews return them.
#[derive(Debug)]
pub struct Preset {
    pub language: &'static str,
    code: &'static str,
    security: &'static str,
    expiry: (&'static str, &'static str),
    pub copy_code: &'static str,
    pub autofill: &'static str,
}

/// The two languages Meta's preview example documents.
pub const PRESETS: [Preset; 2] = [
    Preset {
        language: "en_US",
        code: "*{{1}}* is your verification code.",
        security: "For your security, do not share this code.",
        expiry: ("This code expires in ", " minutes."),
        copy_code: "Copy code",
        autofill: "Autofill",
    },
    Preset {
        language: "es_ES",
        code: "Tu código de verificación es *{{1}}*.",
        security: "Por tu seguridad, no lo compartas.",
        expiry: ("Este código caduca en ", " minutos."),
        copy_code: "Copiar código",
        autofill: "Autocompletar",
    },
];

/// The preset for a template language: Spanish for any `es` locale, else English.
#[must_use]
pub fn preset(language: &str) -> &'static Preset {
    let base = language.split('_').next().unwrap_or(language);
    if base == "es" {
        &PRESETS[1]
    } else {
        &PRESETS[0]
    }
}

impl Preset {
    /// The body with `{{1}}` left in place, as previews show it.
    #[must_use]
    pub fn body(&self, security: bool) -> String {
        if security {
            format!("{} {}", self.code, self.security)
        } else {
            self.code.to_owned()
        }
    }
    #[must_use]
    pub fn footer(&self, minutes: u8) -> String {
        format!("{}{minutes}{}", self.expiry.0, self.expiry.1)
    }
}

impl Authentication {
    /// The delivered body, footer and copy code label for `code`.
    #[must_use]
    pub fn render(&self, language: &str, code: &str) -> (String, Option<String>, String) {
        let preset = preset(language);
        (
            preset
                .body(self.add_security_recommendation)
                .replace("{{1}}", code),
            self.code_expiration_minutes
                .map(|minutes| preset.footer(minutes)),
            self.label(language),
        )
    }
    #[must_use]
    pub fn label(&self, language: &str) -> String {
        self.button_text
            .clone()
            .unwrap_or_else(|| preset(language).copy_code.to_owned())
    }
    /// Meta's bounds: expiration 1 to 90 minutes, a label of 1 to 25 characters.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.code_expiration_minutes
            .is_none_or(|minutes| (1..=90).contains(&minutes))
            && self.button_text.as_ref().is_none_or(|text| {
                !text.trim().is_empty() && text.chars().count() <= BUTTON_TEXT_LIMIT
            })
    }
}
