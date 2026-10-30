//! Business-scoped user IDs (BSUIDs): Meta's per-portfolio user identifier.
//!
//! Meta documents the format, not the derivation: the user's ISO 3166 alpha-2 country,
//! a period, then up to 128 alphanumeric characters, unique to each portfolio-user pair.
//! Palomar derives the suffix deterministically from the scope and phone number, so an
//! ID is stable across restarts without being stored. Parent BSUIDs are not emulated.
use phonenumber::metadata::DATABASE;

use crate::validation::ValidationError;

/// Derive the BSUID for a user's phone number within a business portfolio scope.
///
/// The country is the number's own region; numbers that match no region of a known
/// calling code (such as fictional 555 numbers) use that code's main region, as
/// libphonenumber does.
///
/// # Errors
/// Rejects numbers whose calling code has no ISO country.
pub fn derive(scope: &str, wa_id: &str) -> Result<String, ValidationError> {
    Ok(format!("{}.{:020}", country(wa_id)?, fnv1a(scope, wa_id)))
}

/// Check that a simulated user's phone number can carry a BSUID.
///
/// # Errors
/// Rejects numbers whose calling code has no ISO country.
pub fn validate(wa_id: &str) -> Result<(), ValidationError> {
    country(wa_id).map(drop)
}

/// Whether `value` has the documented BSUID shape. Parent BSUIDs (`US.ENT.…`) do not match.
#[must_use]
pub fn is_bsuid(value: &str) -> bool {
    value.split_once('.').is_some_and(|(country, id)| {
        country.len() == 2
            && country.bytes().all(|byte| byte.is_ascii_uppercase())
            && (1..=128).contains(&id.len())
            && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn country(wa_id: &str) -> Result<String, ValidationError> {
    const UNKNOWN: ValidationError =
        ValidationError("The user's phone number has no WhatsApp country.");
    let number = phonenumber::parse(None, format!("+{wa_id}")).map_err(|_| UNKNOWN)?;
    let id = match number.country().id() {
        Some(id) => id.as_ref().to_owned(),
        None => DATABASE
            .by_code(&number.country().code())
            .and_then(|regions| {
                regions
                    .into_iter()
                    .find(|region| region.is_main_country_for_code())
                    .map(|region| region.id().to_owned())
            })
            .ok_or(UNKNOWN)?,
    };
    // Non-geographic codes (+800, +882, ...) have the region "001", which is no ISO country.
    if id.len() == 2 && id.bytes().all(|byte| byte.is_ascii_uppercase()) {
        Ok(id)
    } else {
        Err(UNKNOWN)
    }
}

/// FNV-1a over `scope`, a separator, and the number: stable across builds and platforms.
fn fnv1a(scope: &str, wa_id: &str) -> u64 {
    [scope.as_bytes(), b"\0", wa_id.as_bytes()]
        .concat()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_carry_the_users_country_and_differ_by_portfolio() {
        let us = derive("1000000000000001", "16505551234").unwrap();
        assert!(us.starts_with("US.") && us.len() == 23, "{us}");
        assert!(is_bsuid(&us));
        assert_eq!(us, derive("1000000000000001", "16505551234").unwrap());
        assert_ne!(us, derive("2000000000000001", "16505551234").unwrap());
        assert!(derive("1", "14165550123").unwrap().starts_with("CA."));
        assert!(derive("1", "5215512345678").unwrap().starts_with("MX."));
        assert!(derive("1", "18095550123").unwrap().starts_with("DO."));
        assert!(derive("1", "447700900123").unwrap().starts_with("GB."));
    }

    #[test]
    fn fictional_numbers_use_the_main_region_and_unknown_codes_fail() {
        assert!(derive("1", "15551230001").unwrap().starts_with("US."));
        assert!(derive("1", "80012345678").is_err());
        assert!(derive("1", "999123").is_err());
    }

    #[test]
    fn only_documented_bsuid_shapes_are_recognized() {
        assert!(is_bsuid("US.13491208655302741918"));
        assert!(is_bsuid("DO.abc123"));
        for value in [
            "US.ENT.11815799212886844830",
            "us.1349",
            "USA.1349",
            "US.",
            "US.13-49",
            "16505551234",
            "bsuid.15551230001",
        ] {
            assert!(!is_bsuid(value), "{value}");
        }
        assert!(!is_bsuid(&format!("US.{}", "1".repeat(129))));
    }
}
