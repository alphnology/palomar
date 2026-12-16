//! Authentication template requests: copy-code components, Meta's read-back shape, bulk
//! upsert and template previews. One-tap and zero-tap buttons are refused explicitly.

use palomar_domain::templates::authentication::{Authentication, PRESETS};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{engine::EngineError, params::Params, state::AppState, templates::Template};

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
enum Part {
    #[serde(alias = "body")]
    Body {
        #[serde(default)]
        add_security_recommendation: Option<bool>,
    },
    #[serde(alias = "footer")]
    Footer {
        #[serde(default)]
        code_expiration_minutes: Option<i64>,
    },
    #[serde(alias = "buttons")]
    Buttons { buttons: Vec<OtpButton> },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OtpButton {
    #[serde(rename = "type")]
    kind: String,
    otp_type: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    autofill_text: Option<String>,
    #[serde(default)]
    supported_apps: Option<Value>,
    #[serde(default)]
    zero_tap_terms_accepted: Option<Value>,
}

const SHAPE: &str = "Authentication templates take a BODY with optional add_security_recommendation, an optional FOOTER with code_expiration_minutes, and BUTTONS with one OTP button; their text is preset.";

/// Reads authentication `components`. `bulk` applies upsert's rule that button `text`
/// and `autofill_text` are not supported.
pub(super) fn components(params: &Params, bulk: bool) -> Result<Authentication, EngineError> {
    let value = params
        .value("components")
        .ok_or(EngineError::Missing("components is required."))?;
    let parts: Vec<Part> =
        super::templates::decode(value).map_err(|_| EngineError::Parameter(SHAPE))?;
    let (mut body, mut footer, mut buttons) = (None, None, None);
    for part in parts {
        let repeated = match part {
            Part::Body {
                add_security_recommendation,
            } => body
                .replace(add_security_recommendation.unwrap_or(false))
                .is_some(),
            Part::Footer {
                code_expiration_minutes,
            } => footer.replace(code_expiration_minutes).is_some(),
            Part::Buttons { buttons: list } => buttons.replace(list).is_some(),
        };
        if repeated {
            return Err(EngineError::Parameter(
                "Each template component type may occur only once.",
            ));
        }
    }
    let security = body.ok_or(EngineError::Parameter(SHAPE))?;
    let [button] = <[OtpButton; 1]>::try_from(buttons.ok_or(EngineError::Parameter(SHAPE))?)
        .map_err(|_| EngineError::Parameter(SHAPE))?;
    if !button.kind.eq_ignore_ascii_case("OTP") {
        return Err(EngineError::Parameter(SHAPE));
    }
    match button.otp_type.to_ascii_uppercase().as_str() {
        "COPY_CODE" => {}
        // Meta documents these; Palomar does not emulate app handshakes yet.
        "ONE_TAP" | "ZERO_TAP" => {
            return Err(EngineError::Invalid(
                "Only COPY_CODE authentication templates are implemented; ONE_TAP and ZERO_TAP are not.",
            ));
        }
        _ => {
            return Err(EngineError::Parameter(
                "otp_type must be COPY_CODE, ONE_TAP, or ZERO_TAP.",
            ));
        }
    }
    if button.autofill_text.is_some()
        || button.supported_apps.is_some()
        || button.zero_tap_terms_accepted.is_some()
    {
        return Err(EngineError::Parameter(
            "autofill_text, supported_apps, and zero_tap_terms_accepted apply only to ONE_TAP and ZERO_TAP buttons.",
        ));
    }
    if bulk && button.text.is_some() {
        return Err(EngineError::Parameter(
            "Bulk upsert does not support the text or autofill_text button properties.",
        ));
    }
    let minutes = footer
        .flatten()
        .map(|minutes| {
            u8::try_from(minutes)
                .ok()
                .filter(|minutes| (1..=90).contains(minutes))
                .ok_or(EngineError::Parameter(
                    "code_expiration_minutes must be from 1 to 90.",
                ))
        })
        .transpose()?;
    let spec = Authentication {
        add_security_recommendation: security,
        code_expiration_minutes: minutes,
        button_text: button.text,
    };
    if !spec.is_valid() {
        return Err(EngineError::Parameter(
            "The copy code button text must contain 1 to 25 characters.",
        ));
    }
    Ok(spec)
}

/// Meta designates the button type as `OTP` on creation and reports it as `URL`
/// afterwards. Meta shows no other read-back detail, so only the label is added.
pub(super) fn read_back(template: &Template, spec: &Authentication) -> Value {
    let mut parts =
        vec![json!({"type":"BODY","add_security_recommendation":spec.add_security_recommendation})];
    if let Some(minutes) = spec.code_expiration_minutes {
        parts.push(json!({"type":"FOOTER","code_expiration_minutes":minutes}));
    }
    parts.push(
        json!({"type":"BUTTONS","buttons":[{"type":"URL","text":spec.label(&template.language)}]}),
    );
    Value::Array(parts)
}

/// `POST /{waba}/upsert_message_templates`.
pub(super) fn upsert(state: &AppState, waba: &str, params: &Params) -> Result<Value, EngineError> {
    if params.value("language").is_some() {
        return Err(EngineError::Parameter(
            "Bulk upsert takes languages, not language.",
        ));
    }
    let name = super::templates::name(params.required("name")?)?.to_owned();
    if super::templates::category(params.required("category")?)?
        != crate::templates::Category::Authentication
    {
        return Err(EngineError::Parameter(
            "Bulk upsert supports only AUTHENTICATION templates.",
        ));
    }
    let value = params
        .value("languages")
        .ok_or(EngineError::Missing("languages is required."))?;
    let languages: Vec<String> = super::templates::decode(value).map_err(|_| {
        EngineError::Parameter("languages must be an array of language and locale codes.")
    })?;
    if languages.is_empty() {
        return Err(EngineError::Parameter(
            "languages must list at least one language.",
        ));
    }
    for language in &languages {
        super::templates::language(language)?;
    }
    let spec = components(params, true)?;
    let ttl = super::templates::ttl(params)?;
    let data = state.upsert_authentication(waba, &name, &languages, &spec, ttl)?;
    Ok(json!({"data": data
        .into_iter()
        .map(|(id, language)| json!({"id":id,"status":"APPROVED","language":language}))
        .collect::<Vec<_>>()}))
}

/// `GET /{waba}/message_template_previews`: Meta's preset text for the two languages
/// its example shows. Meta's page names the filter both `language` and `languages`,
/// and marks `button_types` both optional and required; both names are read, and
/// buttons are listed only when `button_types` is given.
pub(super) fn previews(params: &Params) -> Result<Value, EngineError> {
    if params.string("category")? != Some("AUTHENTICATION") {
        return Err(EngineError::Parameter(
            "Template previews support category AUTHENTICATION only.",
        ));
    }
    let security = params.value("add_security_recommendation").is_some()
        && params.boolean("add_security_recommendation")?;
    let minutes = params
        .value("code_expiration_minutes")
        .map(|value| {
            crate::params::unsigned(value)
                .filter(|minutes| (1..=90).contains(minutes))
                .and_then(|minutes| u8::try_from(minutes).ok())
                .ok_or(EngineError::Parameter(
                    "code_expiration_minutes must be from 1 to 90.",
                ))
        })
        .transpose()?;
    let buttons = params
        .string("button_types")?
        .map(|types| {
            if types.split(',').all(|kind| kind.trim() == "OTP") {
                Ok(())
            } else {
                Err(EngineError::Parameter(
                    "button_types must be OTP for authentication templates.",
                ))
            }
        })
        .transpose()?
        .is_some();
    let filter = params
        .string("languages")?
        .or(params.string("language")?)
        .map(|list| list.split(',').map(str::trim).collect::<Vec<_>>());
    let data = PRESETS
        .iter()
        .filter(|preset| {
            filter
                .as_ref()
                .is_none_or(|list| list.contains(&preset.language))
        })
        .map(|preset| {
            let mut entry = json!({"body":preset.body(security),"language":preset.language});
            if buttons {
                entry["buttons"] =
                    json!([{"autofill_text":preset.autofill,"text":preset.copy_code}]);
            }
            if let Some(minutes) = minutes {
                entry["footer"] = json!(preset.footer(minutes));
            }
            entry
        })
        .collect::<Vec<_>>();
    Ok(json!({"data": data}))
}
