//! Pure identity validation; HTTP adapters map these failures to their protocol envelopes.

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ValidationError(pub &'static str);

/// Trim and validate a business/WABA name.
///
/// # Errors
/// Rejects empty names, more than 100 characters, and control characters.
pub fn account_name(value: &str) -> Result<String, ValidationError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err(ValidationError(
            "Account names require 1 to 100 characters without control characters.",
        ));
    }
    Ok(value.into())
}

/// Normalize a recipient identity by removing an optional leading plus.
///
/// # Errors
/// Requires 3 to 15 ASCII digits after normalization.
pub fn wa_id(value: &str) -> Result<&str, ValidationError> {
    let number = value.strip_prefix('+').unwrap_or(value);
    if !(3..=15).contains(&number.len()) || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ValidationError(
            "Recipient must contain 3 to 15 digits, optionally prefixed with +.",
        ));
    }
    Ok(number)
}

/// Trim and validate a simulated user's display name.
///
/// # Errors
/// Rejects empty names, more than 80 characters, and control characters.
pub fn session_name(value: &str) -> Result<String, ValidationError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 80 || value.chars().any(char::is_control) {
        return Err(ValidationError(
            "Session names require 1 to 80 characters without control characters.",
        ));
    }
    Ok(value.into())
}
