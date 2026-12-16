//! Structured message payloads remain typed, bounded, and independent of transport rendering.

use crate::{
    engine::EngineError,
    model::{MessageContent, MessageType},
    params::Params,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Location {
    #[serde(deserialize_with = "coordinate")]
    pub latitude: f64,
    #[serde(deserialize_with = "coordinate")]
    pub longitude: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl Location {
    pub(crate) fn is_valid(&self) -> bool {
        self.latitude.is_finite()
            && (-90.0..=90.0).contains(&self.latitude)
            && self.longitude.is_finite()
            && (-180.0..=180.0).contains(&self.longitude)
            && [&self.name, &self.address]
                .iter()
                .all(|field| field.as_ref().is_none_or(|value| text(value, 1000)))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ContactName {
    pub formatted_name: String,
    #[serde(flatten)]
    pub parts: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contact {
    pub name: ContactName,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phones: Vec<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emails: Vec<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<std::collections::BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<std::collections::BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birthday: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub(crate) enum RichContent {
    Reaction(crate::reactions::Reaction),
    Interactive(crate::interactive::Interactive),
    Reply(crate::interactive::Reply),
    Location(Location),
    Contacts(Vec<Contact>),
    Button(crate::template_send::ButtonReply),
    NfmReply(crate::flows::messaging::Reply),
    /// The user's own number, shared by tapping a `request_contact_info` button.
    ContactShare(ContactShare),
}

/// What a `request_contact_info` tap shares: the user's own number, no vCard.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ContactShare {
    pub wa_id: String,
}
impl ContactShare {
    /// Meta's sample shows `phone`, `wa_id` and `type`; the phone is the number with a
    /// leading `+`, and `CELL` is the documented sample type.
    fn webhook(&self) -> serde_json::Value {
        serde_json::json!([{
            "origin": "contact_request",
            "phones": [{"phone": format!("+{}", self.wa_id), "wa_id": self.wa_id, "type": "CELL"}],
        }])
    }
}

fn coordinate<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::String(number) => number.parse::<f64>().ok(),
        _ => None,
    }
    .filter(|value| value.is_finite())
    .ok_or_else(|| serde::de::Error::custom("Expected a finite coordinate."))
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}
fn fields(map: &std::collections::BTreeMap<String, String>, allowed: &[&str]) -> bool {
    map.len() <= allowed.len()
        && map
            .iter()
            .all(|(key, value)| allowed.contains(&key.as_str()) && text(value, 256))
}
/// A contact a user shares directly in the chat: Meta adds `origin: "other"` and the
/// contact's vCard to the inbound webhook.
pub(crate) fn shared_contacts(contacts: &[Contact]) -> serde_json::Value {
    serde_json::Value::Array(
        contacts
            .iter()
            .map(|contact| {
                let mut value = serde_json::json!(contact);
                value["vcard"] = serde_json::json!(contact.vcard());
                value["origin"] = serde_json::json!("other");
                value
            })
            .collect(),
    )
}
/// RFC 6350 text escaping for one property value.
fn vcard_text(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace('\n', "\\n")
}
fn vcard_type(entry: &std::collections::BTreeMap<String, String>) -> String {
    entry
        .get("type")
        .map_or_else(String::new, |kind| format!(";TYPE={}", vcard_text(kind)))
}
impl Contact {
    /// The contact as an RFC 6350 vCard. Meta names the format but not its layout; this
    /// is Palomar's rendering of the card's fields.
    pub(crate) fn vcard(&self) -> String {
        let part = |key: &str| {
            self.name
                .parts
                .get(key)
                .map_or_else(String::new, |value| vcard_text(value))
        };
        let mut lines = vec![
            "BEGIN:VCARD".to_owned(),
            "VERSION:4.0".to_owned(),
            format!("FN:{}", vcard_text(&self.name.formatted_name)),
            format!(
                "N:{};{};{};{};{}",
                part("last_name"),
                part("first_name"),
                part("middle_name"),
                part("prefix"),
                part("suffix")
            ),
        ];
        if let Some(org) = &self.org {
            let field = |key: &str| {
                org.get(key)
                    .map_or_else(String::new, |value| vcard_text(value))
            };
            if org.contains_key("company") || org.contains_key("department") {
                lines.push(format!("ORG:{};{}", field("company"), field("department")));
            }
            if let Some(title) = org.get("title") {
                lines.push(format!("TITLE:{}", vcard_text(title)));
            }
        }
        for phone in &self.phones {
            if let Some(number) = phone.get("phone").or_else(|| phone.get("wa_id")) {
                lines.push(format!("TEL{}:{}", vcard_type(phone), vcard_text(number)));
            }
        }
        for email in &self.emails {
            if let Some(address) = email.get("email") {
                lines.push(format!(
                    "EMAIL{}:{}",
                    vcard_type(email),
                    vcard_text(address)
                ));
            }
        }
        for address in &self.addresses {
            let field = |key: &str| {
                address
                    .get(key)
                    .map_or_else(String::new, |value| vcard_text(value))
            };
            lines.push(format!(
                "ADR{}:;;{};{};{};{};{}",
                vcard_type(address),
                field("street"),
                field("city"),
                field("state"),
                field("zip"),
                field("country")
            ));
        }
        for url in &self.urls {
            if let Some(link) = url.get("url") {
                lines.push(format!("URL{}:{}", vcard_type(url), link));
            }
        }
        if let Some(birthday) = &self.birthday {
            lines.push(format!("BDAY:{birthday}"));
        }
        lines.push("END:VCARD".to_owned());
        lines.join("\r\n") + "\r\n"
    }
    fn validate(&self) -> bool {
        text(&self.name.formatted_name, 256)
            && !self.name.parts.is_empty()
            && fields(
                &self.name.parts,
                &["first_name", "last_name", "middle_name", "suffix", "prefix"],
            )
            && [&self.phones, &self.emails, &self.addresses, &self.urls]
                .iter()
                .all(|items| items.len() <= 10 && items.iter().all(|item| !item.is_empty()))
            && self.phones.iter().all(|phone| {
                fields(phone, &["phone", "type", "wa_id"])
                    && (phone.contains_key("phone") || phone.contains_key("wa_id"))
                    && phone
                        .get("wa_id")
                        .is_none_or(|id| crate::params::wa_id(id).is_ok())
            })
            && self
                .emails
                .iter()
                .all(|email| fields(email, &["email", "type"]) && email.contains_key("email"))
            && self.addresses.iter().all(|address| {
                fields(
                    address,
                    &[
                        "street",
                        "city",
                        "state",
                        "zip",
                        "country",
                        "country_code",
                        "type",
                    ],
                )
            })
            && self.urls.iter().all(|url| {
                fields(url, &["url", "type"])
                    && url.get("url").is_some_and(|value| {
                        reqwest::Url::parse(value).is_ok_and(|url| {
                            matches!(url.scheme(), "https" | "http")
                                && url.host_str().is_some()
                                && url.username().is_empty()
                                && url.password().is_none()
                        })
                    })
            })
            && self.org.as_ref().is_none_or(|org| {
                !org.is_empty() && fields(org, &["company", "department", "title"])
            })
            && self.birthday.as_ref().is_none_or(|value| valid_date(value))
    }
}
fn valid_date(value: &str) -> bool {
    let parts: Vec<_> = value.split('-').collect();
    if parts.len() != 3
        || parts[0].len() != 4
        || parts[1].len() != 2
        || parts[2].len() != 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        parts[0].parse::<u32>(),
        parts[1].parse::<u32>(),
        parts[2].parse::<u32>(),
    ) else {
        return false;
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days
}

impl RichContent {
    pub(crate) fn parse(kind: &str, params: &Params) -> Result<Self, EngineError> {
        let value = match params.value(kind) {
            Some(serde_json::Value::String(value)) => serde_json::from_str(value)
                .map_err(|_| EngineError::Invalid("Invalid structured message JSON."))?,
            Some(value) => value.clone(),
            None => {
                return Err(EngineError::Missing(
                    "A payload matching the message type is required.",
                ));
            }
        };
        match kind {
            "location" => {
                let location: Location = serde_json::from_value(value).map_err(|_| {
                    EngineError::Invalid(
                        "Location requires numeric latitude/longitude and optional name/address.",
                    )
                })?;
                if !location.is_valid() {
                    return Err(EngineError::Invalid(
                        "Use valid latitude/longitude and location labels of 1 to 1000 characters.",
                    ));
                }
                Ok(Self::Location(location))
            }
            "contacts" => {
                let contacts: Vec<Contact> = serde_json::from_value(value).map_err(|_| {
                    EngineError::Invalid(
                        "Contacts require an array of contact cards with string fields.",
                    )
                })?;
                if contacts.is_empty()
                    || contacts.len() > 10
                    || !contacts.iter().all(Contact::validate)
                {
                    return Err(EngineError::Invalid(
                        "Send 1 to 10 contact cards with formatted name, at least one name component, and up to 10 entries per field; use supported fields and valid birthdays/HTTP URLs.",
                    ));
                }
                Ok(Self::Contacts(contacts))
            }
            _ => Err(EngineError::UnsupportedType),
        }
    }
    pub const fn kind(&self) -> MessageType {
        match self {
            Self::Interactive(_) | Self::Reply(_) | Self::NfmReply(_) => MessageType::Interactive,
            Self::Reaction(_) => MessageType::Reaction,
            Self::Location(_) => MessageType::Location,
            Self::Contacts(_) | Self::ContactShare(_) => MessageType::Contacts,
            Self::Button(_) => MessageType::Button,
        }
    }
    pub fn into_message(self) -> MessageContent {
        let body = match &self {
            Self::Reaction(reaction) => reaction.emoji.clone(),
            Self::Interactive(interactive) => interactive.body.as_ref().map_or_else(
                || {
                    if interactive.r#type == "product" {
                        "Product".to_owned()
                    } else {
                        "Call permission request".to_owned()
                    }
                },
                |body| body.text.clone(),
            ),
            Self::Reply(reply) => reply.summary(),
            Self::Button(reply) => reply.text.clone(),
            Self::NfmReply(reply) => reply.body.clone(),
            Self::ContactShare(share) => format!("+{}", share.wa_id),
            Self::Location(location) => format!(
                "{}{}, {}{}",
                location
                    .name
                    .as_ref()
                    .map_or_else(String::new, |name| format!("{name}\n")),
                location.latitude,
                location.longitude,
                location
                    .address
                    .as_ref()
                    .map_or_else(String::new, |address| format!("\n{address}"))
            ),
            Self::Contacts(contacts) => contacts
                .iter()
                .map(|contact| contact.name.formatted_name.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        };
        MessageContent::Rich { body, rich: self }
    }
    pub fn webhook(&self) -> (&'static str, serde_json::Value) {
        match self {
            Self::Reaction(value) => ("reaction", serde_json::json!(value)),
            Self::Interactive(value) => ("interactive", serde_json::json!(value)),
            Self::Reply(value) => ("interactive", serde_json::json!(value)),
            Self::Location(value) => ("location", serde_json::json!(value)),
            Self::Contacts(value) => ("contacts", serde_json::json!(value)),
            Self::ContactShare(share) => ("contacts", share.webhook()),
            Self::Button(value) => ("button", serde_json::json!(value)),
            Self::NfmReply(value) => (
                "interactive",
                serde_json::json!({"type":"nfm_reply","nfm_reply":value}),
            ),
        }
    }
}
