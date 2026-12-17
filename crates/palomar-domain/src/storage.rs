//! In-country storage settings from Meta's Local Storage guide (v21+).
//! This models configuration and registration preconditions, not physical data locality.

use crate::{phone::Registration, validation::ValidationError};
use serde::{Deserialize, Serialize};

/// Regions listed by Meta's Local Storage guide in the checked documentation snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Region {
    Au,
    Id,
    In,
    Jp,
    Sg,
    Kr,
    De,
    Ch,
    Gb,
    Br,
    Bh,
    Za,
    Ae,
    Ca,
}

/// Exactly one documented storage change; unsupported fields/statuses fail decoding.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "status", deny_unknown_fields)]
pub enum Change {
    #[serde(rename = "IN_COUNTRY_STORAGE_ENABLED")]
    Enable { data_localization_region: Region },
    #[serde(rename = "IN_COUNTRY_STORAGE_DISABLED")]
    Disable {},
}
impl Change {
    /// Resolve a validated change while enforcing Meta's deregistration precondition.
    ///
    /// # Errors
    /// A registered number must first be deregistered before changing storage.
    pub fn for_registration(
        self,
        registration: Registration,
    ) -> Result<Option<Region>, ValidationError> {
        if registration != Registration::Deregistered {
            return Err(ValidationError(
                "Deregister the business phone number before changing storage configuration.",
            ));
        }
        Ok(match self {
            Self::Enable {
                data_localization_region,
            } => Some(data_localization_region),
            Self::Disable {} => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn storage_changes_require_deregistration() {
        for change in [
            Change::Enable {
                data_localization_region: Region::In,
            },
            Change::Disable {},
        ] {
            assert!(change.for_registration(Registration::Registered).is_err());
            assert!(change.for_registration(Registration::Deregistered).is_ok());
        }
    }
    #[test]
    fn supported_regions_and_exact_guide_shapes_decode() {
        for region in [
            "AU", "ID", "IN", "JP", "SG", "KR", "DE", "CH", "GB", "BR", "BH", "ZA", "AE", "CA",
        ] {
            let change: Change = serde_json::from_value(
                json!({"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":region}),
            )
            .unwrap();
            let value = change
                .for_registration(Registration::Deregistered)
                .unwrap()
                .unwrap();
            assert_eq!(serde_json::to_value(value).unwrap(), region);
        }
        for value in [
            json!({"status":"IN_COUNTRY_STORAGE_ENABLED"}),
            json!({"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":"US"}),
            json!({"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":"in"}),
            json!({"status":"in_country_storage_enabled","data_localization_region":"IN"}),
            json!({"status":"NO_STORAGE_ENABLED","retention_minutes":60}),
            json!({"enabled":true,"region":"IN"}),
            json!({"status":"IN_COUNTRY_STORAGE_DISABLED","extra":true}),
        ] {
            assert!(serde_json::from_value::<Change>(value).is_err());
        }
    }
}
