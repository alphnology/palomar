//! A business number's legal entity details (`/{phone}/business_compliance_info`).
//!
//! Rules follow Meta's reference: `entity_name` is 2 to 128 characters,
//! `entity_type_custom` is required with `OTHER` and refused with any other type,
//! `is_registered` is allowed only with `OTHER` and `PARTNERSHIP`, the grievance officer
//! needs a name and an email, customer care needs an email, and emails are under 128
//! characters. Meta asks for "valid" emails and phone numbers "in international format
//! with country code" without a precise rule, so Palomar requires one `@` with text on
//! both sides and no spaces, and `+` followed by 3 to 15 digits. A write replaces the
//! stored details. `entity_type` is returned as written, in the request's uppercase
//! spelling.

use serde::{Deserialize, Serialize};

use crate::validation::ValidationError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityType {
    LimitedLiabilityPartnership,
    SoleProprietorship,
    Partnership,
    PublicCompany,
    PrivateCompany,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrievanceOfficer {
    pub name: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landline_number: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerCare {
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landline_number: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceInfo {
    pub entity_name: String,
    pub entity_type: EntityType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_type_custom: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_registered: Option<bool>,
    pub grievance_officer_details: GrievanceOfficer,
    pub customer_care_details: CustomerCare,
}

/// A `POST /{phone}/business_compliance_info` body before validation.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComplianceRequest {
    pub messaging_product: Option<String>,
    pub entity_name: Option<String>,
    pub entity_type: Option<String>,
    pub entity_type_custom: Option<String>,
    pub is_registered: Option<bool>,
    pub grievance_officer_details: Option<GrievanceOfficer>,
    pub customer_care_details: Option<CustomerCare>,
}

impl ComplianceInfo {
    /// Validate a write against Meta's documented rules.
    ///
    /// # Errors
    /// Any rule in the module documentation.
    pub fn new(request: ComplianceRequest) -> Result<Self, ValidationError> {
        if request.messaging_product.as_deref() != Some("whatsapp") {
            return Err(ValidationError("messaging_product must be whatsapp."));
        }
        let entity_name = request
            .entity_name
            .filter(|name| (2..=128).contains(&name.chars().count()))
            .ok_or(ValidationError(
                "entity_name must be between 2 and 128 characters.",
            ))?;
        let entity_type = request
            .entity_type
            .as_deref()
            .and_then(entity_type)
            .ok_or(ValidationError(
                "entity_type must be LIMITED_LIABILITY_PARTNERSHIP, SOLE_PROPRIETORSHIP, PARTNERSHIP, PUBLIC_COMPANY, PRIVATE_COMPANY, or OTHER.",
            ))?;
        let other = entity_type == EntityType::Other;
        match (&request.entity_type_custom, other) {
            (None, true) => {
                return Err(ValidationError(
                    "entity_type_custom is mandatory when entity_type is OTHER.",
                ));
            }
            (Some(custom), true) if custom.trim().is_empty() => {
                return Err(ValidationError(
                    "entity_type_custom is mandatory when entity_type is OTHER.",
                ));
            }
            (Some(_), false) => {
                return Err(ValidationError(
                    "entity_type_custom cannot be used with entity types other than OTHER.",
                ));
            }
            _ => {}
        }
        if request.is_registered.is_some()
            && !matches!(entity_type, EntityType::Other | EntityType::Partnership)
        {
            return Err(ValidationError(
                "is_registered can only be used with the OTHER or PARTNERSHIP entity types.",
            ));
        }
        let officer = request.grievance_officer_details.ok_or(ValidationError(
            "grievance_officer_details with a name and an email is required.",
        ))?;
        if officer.name.trim().is_empty() {
            return Err(ValidationError(
                "grievance_officer_details name is required.",
            ));
        }
        contact(
            &officer.email,
            [&officer.mobile_number, &officer.landline_number],
        )?;
        let care = request.customer_care_details.ok_or(ValidationError(
            "customer_care_details with an email is required.",
        ))?;
        contact(&care.email, [&care.mobile_number, &care.landline_number])?;
        Ok(Self {
            entity_name,
            entity_type,
            entity_type_custom: request.entity_type_custom,
            is_registered: request.is_registered,
            grievance_officer_details: officer,
            customer_care_details: care,
        })
    }
}

fn entity_type(value: &str) -> Option<EntityType> {
    Some(match value {
        "LIMITED_LIABILITY_PARTNERSHIP" => EntityType::LimitedLiabilityPartnership,
        "SOLE_PROPRIETORSHIP" => EntityType::SoleProprietorship,
        "PARTNERSHIP" => EntityType::Partnership,
        "PUBLIC_COMPANY" => EntityType::PublicCompany,
        "PRIVATE_COMPANY" => EntityType::PrivateCompany,
        "OTHER" => EntityType::Other,
        _ => return None,
    })
}

fn contact(email: &str, phones: [&Option<String>; 2]) -> Result<(), ValidationError> {
    let valid_email = email.chars().count() < 128
        && !email.chars().any(char::is_whitespace)
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        });
    if !valid_email {
        return Err(ValidationError(
            "Email addresses must be valid and under 128 characters.",
        ));
    }
    for phone in phones.into_iter().flatten() {
        let valid = phone.strip_prefix('+').is_some_and(|digits| {
            (3..=15).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
        });
        if !valid {
            return Err(ValidationError(
                "Phone numbers must be in international format: + and the country code.",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(changes: &serde_json::Value) -> ComplianceRequest {
        let mut body = serde_json::json!({
            "messaging_product": "whatsapp",
            "entity_name": "Acme",
            "entity_type": "PARTNERSHIP",
            "is_registered": true,
            "grievance_officer_details": {"name": "Chandravati P.", "email": "g@example.com",
                "mobile_number": "+913854559033"},
            "customer_care_details": {"email": "care@example.com", "landline_number": "+913857808562"}
        });
        for (key, value) in changes.as_object().unwrap() {
            if value.is_null() {
                body.as_object_mut().unwrap().remove(key);
            } else {
                body[key] = value.clone();
            }
        }
        serde_json::from_value(body).unwrap()
    }

    fn error(changes: &serde_json::Value) -> &'static str {
        ComplianceInfo::new(request(changes)).unwrap_err().0
    }

    #[test]
    fn a_documented_request_is_accepted() {
        let info = ComplianceInfo::new(request(&serde_json::json!({}))).unwrap();
        assert_eq!(info.entity_type, EntityType::Partnership);
        assert_eq!(info.is_registered, Some(true));
        let other = serde_json::json!({"entity_type": "OTHER", "entity_type_custom": "Trust"});
        assert!(ComplianceInfo::new(request(&other)).is_ok());
        let name = "a".repeat(128);
        assert!(ComplianceInfo::new(request(&serde_json::json!({"entity_name": name}))).is_ok());
    }

    #[test]
    fn documented_rules_are_enforced() {
        use serde_json::json;
        let cases = [
            (
                json!({"messaging_product": null}),
                "messaging_product must be whatsapp.",
            ),
            (
                json!({"entity_name": "A"}),
                "entity_name must be between 2 and 128 characters.",
            ),
            (
                json!({"entity_name": "a".repeat(129)}),
                "entity_name must be between 2 and 128 characters.",
            ),
            (
                json!({"entity_type": "Partnership"}),
                "entity_type must be LIMITED_LIABILITY_PARTNERSHIP, SOLE_PROPRIETORSHIP, PARTNERSHIP, PUBLIC_COMPANY, PRIVATE_COMPANY, or OTHER.",
            ),
            (
                json!({"entity_type": "OTHER"}),
                "entity_type_custom is mandatory when entity_type is OTHER.",
            ),
            (
                json!({"entity_type": "PRIVATE_COMPANY", "is_registered": null, "entity_type_custom": "X"}),
                "entity_type_custom cannot be used with entity types other than OTHER.",
            ),
            (
                json!({"entity_type": "PUBLIC_COMPANY"}),
                "is_registered can only be used with the OTHER or PARTNERSHIP entity types.",
            ),
            (
                json!({"grievance_officer_details": null}),
                "grievance_officer_details with a name and an email is required.",
            ),
            (
                json!({"grievance_officer_details": {"name": " ", "email": "g@example.com"}}),
                "grievance_officer_details name is required.",
            ),
            (
                json!({"customer_care_details": null}),
                "customer_care_details with an email is required.",
            ),
            (
                json!({"customer_care_details": {"email": "not-an-email"}}),
                "Email addresses must be valid and under 128 characters.",
            ),
            (
                json!({"customer_care_details": {"email": format!("{}@example.com", "a".repeat(116))}}),
                "Email addresses must be valid and under 128 characters.",
            ),
            (
                json!({"customer_care_details": {"email": "c@example.com", "mobile_number": "913854559033"}}),
                "Phone numbers must be in international format: + and the country code.",
            ),
        ];
        for (changes, message) in cases {
            assert_eq!(error(&changes), message, "{changes}");
        }
    }
}
