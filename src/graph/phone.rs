//! Translate Graph phone operations into validated lifecycle commands and profile patches.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    params::Params,
    phone::{Command, Pin, ProfilePatch, Registration, SearchVisibility, Verification},
    state::AppState,
};

/// Meta sets the picture from a Resumable Upload API handle. Palomar keeps no image bytes,
/// so the profile gets a stable local URL named after the upload's SHA-256; requesting it
/// serves nothing. Requiring a JPEG or PNG is an emulator rule: Meta documents none.
fn profile_picture(state: &AppState, params: &Params) -> Result<Option<String>, EngineError> {
    if params.value("profile_picture_url").is_some() {
        return Err(EngineError::Invalid(
            "profile_picture_url is read-only; set the picture with profile_picture_handle.",
        ));
    }
    let Some(handle) = params.string("profile_picture_handle")? else {
        return Ok(None);
    };
    let db = state.inner.db.read();
    let file = db.uploads.get(handle).ok_or(EngineError::Parameter(
        "The profile picture handle is invalid or expired.",
    ))?;
    let extension = match file.mime_type.as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        _ => {
            return Err(EngineError::Parameter(
                "profile_picture_handle must name an uploaded JPEG or PNG image.",
            ));
        }
    };
    Ok(Some(format!(
        "{}/_palomar/profile-pictures/{}.{extension}",
        state.inner.config.base_url(),
        file.sha256
    )))
}

fn profile_patch(state: &AppState, params: &Params) -> Result<ProfilePatch, EngineError> {
    product(params)?;
    let mut patch = ProfilePatch {
        about: bounded(params, "about", 139)?,
        address: bounded(params, "address", 256)?,
        description: bounded(params, "description", 256)?,
        email: bounded(params, "email", 128)?,
        vertical: bounded(params, "vertical", 32)?,
        websites: None,
        profile_picture_url: profile_picture(state, params)?,
    };
    if patch
        .about
        .as_ref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(EngineError::Invalid(
            "about must contain 1 to 139 characters.",
        ));
    }
    if let Some(email) = &patch.email
        && !email.is_empty()
    {
        let valid = email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.contains('@')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
        if !valid || email.chars().any(char::is_whitespace) {
            return Err(EngineError::Invalid(
                "email must be empty or a valid email address.",
            ));
        }
    }
    if let Some(vertical) = &patch.vertical
        && !VERTICALS.contains(&vertical.as_str())
    {
        return Err(EngineError::Invalid("Unsupported business vertical."));
    }
    if let Some(value) = params.value("websites") {
        let parsed;
        let values = if let Some(text) = value.as_str() {
            parsed = serde_json::from_str::<Value>(text).map_err(|_| {
                EngineError::Invalid("websites must be an array of up to two HTTP(S) URLs.")
            })?;
            &parsed
        } else {
            value
        };
        let values =
            values
                .as_array()
                .filter(|values| values.len() <= 2)
                .ok_or(EngineError::Invalid(
                    "websites must be an array of up to two HTTP(S) URLs.",
                ))?;
        patch.websites = Some(values.iter().map(|value| {
                let text = value.as_str().ok_or(EngineError::Invalid("Each website must be a string."))?;
                let url = reqwest::Url::parse(text).map_err(|_|EngineError::Invalid("Each website must be an absolute HTTP(S) URL."))?;
                if text.chars().count()>256 || text.chars().any(char::is_control) || !matches!(url.scheme(),"http"|"https") || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() { return Err(EngineError::Invalid("Each website must be an HTTP(S) URL of at most 256 characters without credentials.")); }
                Ok(text.into())
            }).collect::<Result<_,_>>()?);
    }
    if patch.about.is_none()
        && patch.address.is_none()
        && patch.description.is_none()
        && patch.email.is_none()
        && patch.websites.is_none()
        && patch.vertical.is_none()
        && patch.profile_picture_url.is_none()
    {
        return Err(EngineError::Missing(
            "Supply at least one supported profile field.",
        ));
    }
    Ok(patch)
}

const VERTICALS: &[&str] = &[
    "OTHER",
    "AUTO",
    "BEAUTY",
    "APPAREL",
    "EDU",
    "ENTERTAIN",
    "EVENT_PLAN",
    "FINANCE",
    "GROCERY",
    "GOVT",
    "HOTEL",
    "HEALTH",
    "NONPROFIT",
    "PROF_SERVICES",
    "RETAIL",
    "TRAVEL",
    "RESTAURANT",
    "ALCOHOL",
    "ONLINE_GAMBLING",
    "PHYSICAL_GAMBLING",
    "OTC_DRUGS",
];

fn bounded(params: &Params, key: &str, limit: usize) -> Result<Option<String>, EngineError> {
    let value = params.string(key)?;
    if value.is_some_and(|value| {
        value.chars().count() > limit
            || value
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
    }) {
        return Err(EngineError::Invalid(
            "Profile field exceeds its character limit or contains control characters.",
        ));
    }
    Ok(value.map(str::to_owned))
}

fn product(params: &Params) -> Result<(), EngineError> {
    if params.required("messaging_product")? != "whatsapp" {
        return Err(EngineError::Invalid("messaging_product must be whatsapp."));
    }
    Ok(())
}

pub(super) fn handles(edge: Option<&str>, method: &Method) -> bool {
    matches!(
        edge,
        Some(
            "register"
                | "deregister"
                | "request_code"
                | "verify_code"
                | "whatsapp_business_profile"
        )
    ) || (edge.is_none() && *method == Method::POST)
}

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    edge: Option<&str>,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if edge == Some("whatsapp_business_profile") && *method == Method::GET {
        let db = state.inner.db.read();
        let phone = db
            .phone_settings
            .get(id)
            .ok_or(EngineError::Invalid("Unknown business phone number."))?;
        let mut profile = json!(phone.profile());
        if let Some(fields) = params.fields() {
            select(&mut profile, fields)?;
        }
        return Ok(json!({"data":[profile]}));
    }
    if *method != Method::POST {
        return Err(EngineError::Invalid("Unsupported phone operation."));
    }
    let command = match edge {
        Some("register") => {
            product(params)?;
            Command::Register(Pin::parse(params.required("pin")?)?)
        }
        Some("deregister") => Command::Deregister,
        Some("request_code") => {
            if !matches!(params.required("code_method")?, "SMS" | "VOICE") {
                return Err(EngineError::Invalid("code_method must be SMS or VOICE."));
            }
            let language = params.required("language")?;
            if !(2..=16).contains(&language.len())
                || !language
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            {
                return Err(EngineError::Invalid(
                    "language must be a language code such as en or en_US.",
                ));
            }
            Command::RequestCode
        }
        Some("verify_code") => {
            let code = params.required("code")?;
            Pin::parse(code)?;
            Command::VerifyCode(code.into())
        }
        Some("whatsapp_business_profile") => Command::UpdateProfile(profile_patch(state, params)?),
        None => configure(params)?,
        _ => return Err(EngineError::Invalid("Unsupported phone operation.")),
    };
    state.update_phone(id, command)?;
    Ok(json!({"success":true}))
}

/// `POST /{phone-id}` takes any of `pin`, `new_display_name` and `search_visibility`,
/// alone or together.
fn configure(params: &Params) -> Result<Command, EngineError> {
    let pin = params.string("pin")?.map(Pin::parse).transpose()?;
    let display_name = params
        .string("new_display_name")?
        .map(palomar_domain::phone::display_name)
        .transpose()?;
    let search_visibility = params
        .string("search_visibility")?
        .map(SearchVisibility::parse)
        .transpose()?;
    if pin.is_none() && display_name.is_none() && search_visibility.is_none() {
        return Err(EngineError::Missing(
            "Supply pin, new_display_name, or search_visibility.",
        ));
    }
    Ok(Command::Configure {
        pin,
        display_name,
        search_visibility,
    })
}

/// Phone fields Meta returns only once a display name change was requested.
/// `last_onboarded_time` dates Embedded Signup onboarding, which Palomar does not emulate,
/// so the field is accepted but never has a value.
pub(super) const OPTIONAL_FIELDS: &[&str] =
    &["new_display_name", "new_name_status", "last_onboarded_time"];

fn select(value: &mut Value, fields: &str) -> Result<(), EngineError> {
    let selected: Vec<_> = fields.split(',').map(str::trim).collect();
    let object = value
        .as_object_mut()
        .ok_or(EngineError::Invalid("Profile fields are unavailable."))?;
    if selected.iter().any(|field| !object.contains_key(*field)) {
        return Err(EngineError::Invalid(
            "An unknown profile field was requested.",
        ));
    }
    object.retain(|key, _| selected.contains(&key.as_str()));
    Ok(())
}

pub(super) fn details(state: &AppState, id: &str) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let phone = db
        .phone_numbers
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?;
    let settings = db
        .phone_settings
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?;
    // NOT_APPLICABLE is a documented platform value; Meta does not say when it applies, so
    // Palomar reports it until the number is registered on Cloud API. Meta documents no
    // throughput levels, so throughput keeps its default.
    let platform_type = if settings.registration() == Registration::Registered {
        "CLOUD_API"
    } else {
        "NOT_APPLICABLE"
    };
    let mut details = json!({
        "id": id,
        "display_phone_number": phone.display_number,
        "verified_name": phone.verified_name,
        "status": if settings.registration() == Registration::Registered { "CONNECTED" } else { "DISCONNECTED" },
        "code_verification_status": if settings.verification() == Verification::Verified { "VERIFIED" } else { "NOT_VERIFIED" },
        "quality_rating": "GREEN",
        "name_status": "APPROVED",
        // Deprecated by Meta; kept for older clients alongside its replacement.
        "messaging_limit_tier": "TIER_1K",
        "whatsapp_business_manager_messaging_limit": super::nodes::MESSAGING_LIMIT,
        "health_status": super::nodes::health_status(&db, &phone.waba_id, Some(id)),
        "webhook_configuration": super::nodes::webhook_configuration(&db, &phone.waba_id, id),
        "throughput": {"level": "STANDARD"},
        "platform_type": platform_type,
        // Emulated numbers are live Cloud API numbers, not WhatsApp Business app ones.
        "account_mode": "LIVE",
        "is_on_biz_app": false,
        "conversational_automation": settings.conversational_automation(),
        // Official Business Account applications are not emulated, so no number has one:
        // the status is the guide's example for a number without an application.
        "is_official_business_account": false,
        "official_business_account": {"oba_status": "NOT_STARTED"},
    });
    if let Some(change) = settings.name_change() {
        details["new_display_name"] = json!(change.display_name);
        details["new_name_status"] = json!(change.status);
    }
    Ok(details)
}
