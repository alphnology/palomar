//! Appointment values from Meta's booking-template guide. Notes are literal only:
//! the guide disagrees on the send-time name for note parameters.

use super::{Button, Component, HeaderFormat, ParameterFormat, checked_text, invalid, variables};
use crate::validation::ValidationError;
use serde::{Deserialize, Serialize};
use url::Url as ParsedUrl;

/// A booking link is fixed, or ends in the one positional suffix `{{1}}`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Url {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Vec<String>>,
}

/// Literal note text; parameterized notes remain explicitly unsupported.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    pub text: String,
}

/// Values supplied in the send's `action.booking_status`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub start_datetime: String,
    pub end_datetime: Option<String>,
    pub location: Option<String>,
    pub phone_number: Option<String>,
    pub email: Option<String>,
    pub booking_url: Option<String>,
    pub booking_management_url: Option<String>,
}

/// Accepted values, frozen separately from later template edits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub start_datetime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_datetime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booking_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booking_management_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

pub(super) fn present(components: &[Component]) -> bool {
    components.iter().any(|component| matches!(component,
        Component::Buttons { buttons } if buttons.iter().any(|button| matches!(button, Button::BookingStatus { .. }))))
}

pub(super) fn combinations(components: &[Component]) -> Result<(), ValidationError> {
    if !present(components) {
        return Ok(());
    }
    if !components.iter().any(|c| {
        matches!(
            c,
            Component::Header {
                format: HeaderFormat::Text,
                ..
            }
        )
    }) || components.iter().any(|c| {
        !matches!(
            c,
            Component::Header { .. }
                | Component::Body { .. }
                | Component::Footer { .. }
                | Component::Buttons { .. }
        )
    }) {
        return Err(invalid(
            "Booking templates require a TEXT header, BODY and one BOOKING_STATUS button, with an optional footer.",
        ));
    }
    Ok(())
}

pub(super) fn validate_options(
    url: Option<&Url>,
    management: Option<&Url>,
    notes: Option<&Notes>,
) -> Result<(), ValidationError> {
    for link in [url, management].into_iter().flatten() {
        web_url(&link.url)?;
        let names = variables(&link.url, ParameterFormat::Positional, 1)?;
        if !names.is_empty()
            && (!link.url.ends_with("{{1}}") || link.url.matches("{{").count() != 1)
        {
            return Err(invalid(
                "A booking URL may contain only a final {{1}} suffix.",
            ));
        }
        match (names.is_empty(), &link.example) {
            (true, None) => {}
            (false, Some(examples)) if examples.len() == 1 && !examples[0].trim().is_empty() => {}
            _ => {
                return Err(invalid(
                    "A variable booking URL requires one suffix example; a fixed URL takes none.",
                ));
            }
        }
    }
    if let Some(notes) = notes {
        checked_text(&notes.text, 1024)?;
        if notes.text.contains("{{") || notes.text.contains("}}") {
            return Err(invalid(
                "Parameterized booking notes are not emulated while Meta's parameter-name examples disagree.",
            ));
        }
        let lower = notes.text.to_ascii_lowercase();
        if lower.matches("https://").count() + lower.matches("http://").count() > 3 {
            return Err(invalid("Booking notes contain at most three web links."));
        }
    }
    Ok(())
}

impl Request {
    /// Resolve URLs and freeze the supplied appointment data.
    ///
    /// # Errors
    /// Rejects invalid dates, missing contact details, oversized fields and wrong URL suffixes.
    pub fn resolve(
        &self,
        url: Option<&Url>,
        management: Option<&Url>,
        notes: Option<&Notes>,
    ) -> Result<Details, ValidationError> {
        if !datetime(&self.start_datetime)
            || self.end_datetime.as_deref().is_some_and(|v| !datetime(v))
        {
            return Err(invalid(
                "Booking dates must be ISO 8601 date-times with a time zone.",
            ));
        }
        if self.location.is_none() && self.phone_number.is_none() && self.booking_url.is_none() {
            return Err(invalid(
                "Supply at least one of location, booking_url or phone_number for the booking.",
            ));
        }
        for (value, limit) in [(&self.location, 100), (&self.email, 254)] {
            if let Some(value) = value {
                checked_text(value, limit)?;
            }
        }
        if self
            .phone_number
            .as_ref()
            .is_some_and(|v| v.trim().is_empty() || v.chars().any(char::is_control))
        {
            return Err(invalid("Booking phone_number must be nonempty text."));
        }
        Ok(Details {
            start_datetime: self.start_datetime.clone(),
            end_datetime: self.end_datetime.clone(),
            location: self.location.clone(),
            phone_number: self.phone_number.clone(),
            email: self.email.clone(),
            booking_url: resolve_url(url, self.booking_url.as_deref())?,
            booking_management_url: resolve_url(
                management,
                self.booking_management_url.as_deref(),
            )?,
            notes: notes.map(|notes| notes.text.clone()),
        })
    }
}

fn resolve_url(
    base: Option<&Url>,
    suffix: Option<&str>,
) -> Result<Option<String>, ValidationError> {
    match (base, suffix) {
        (None, None) => Ok(None),
        (Some(base), Some(suffix)) if base.url.ends_with("{{1}}") && !suffix.trim().is_empty() => {
            let url = format!("{}{suffix}", base.url.trim_end_matches("{{1}}"));
            web_url(&url)?;
            Ok(Some(url))
        }
        (Some(base), None) if !base.url.contains("{{") => Ok(Some(base.url.clone())),
        _ => Err(invalid(
            "Booking URL suffixes must match the URLs defined on the template.",
        )),
    }
}

fn web_url(value: &str) -> Result<(), ValidationError> {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));
    if value.chars().count() <= 2000
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        && rest.is_some_and(|v| !v.is_empty() && !v.starts_with('/'))
        // Validate URL structure without rewriting the accepted template text.
        // A final placeholder is a template expression, not a literal URL host.
        && ParsedUrl::parse(&value.replace("{{1}}", "example"))
            .is_ok_and(|url| url.host_str().is_some())
    {
        Ok(())
    } else {
        Err(invalid(
            "Booking URLs must be HTTP(S) URLs of at most 2000 characters without spaces.",
        ))
    }
}

// The guide's supported examples use RFC3339-style ISO 8601 with an explicit offset.
fn datetime(value: &str) -> bool {
    if !value.is_ascii() {
        return false;
    }
    let Some((date, time)) = value.split_once('T') else {
        return false;
    };
    if date.len() != 10
        || &date[4..5] != "-"
        || &date[7..8] != "-"
        || !date
            .bytes()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        date[..4].parse::<u32>(),
        date[5..7].parse::<u32>(),
        date[8..].parse::<u32>(),
    ) else {
        return false;
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    if day == 0 || day > days {
        return false;
    }
    let time = if let Some(time) = time.strip_suffix('Z') {
        time
    } else {
        if time.len() < 6 {
            return false;
        }
        let (time, offset) = time.split_at(time.len() - 6);
        if !matches!(&offset[..1], "+" | "-")
            || &offset[3..4] != ":"
            || !offset[1..3]
                .bytes()
                .chain(offset[4..].bytes())
                .all(|byte| byte.is_ascii_digit())
            || offset[1..3].parse::<u32>().map_or(true, |v| v > 23)
            || offset[4..].parse::<u32>().map_or(true, |v| v > 59)
        {
            return false;
        }
        time
    };
    let (clock, fraction) = time
        .split_once('.')
        .map_or((time, None), |(c, f)| (c, Some(f)));
    clock.len() == 8
        && &clock[2..3] == ":"
        && &clock[5..6] == ":"
        && clock
            .bytes()
            .enumerate()
            .all(|(index, byte)| matches!(index, 2 | 5) || byte.is_ascii_digit())
        && clock[..2].parse::<u32>().is_ok_and(|v| v < 24)
        && clock[3..5].parse::<u32>().is_ok_and(|v| v < 60)
        && clock[6..].parse::<u32>().is_ok_and(|v| v < 60)
        && fraction.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::{datetime, web_url};

    #[test]
    fn booking_links_require_a_real_http_url_without_normalizing_template_text() {
        for value in [
            "https://booking.example.test/appointments/{{1}}",
            "https://booking.example.test/appointments?reference={{1}}",
            "http://localhost:4590/booking",
            "https://[::1]:4590/booking",
            "https://booking.example.test/appointments#details",
        ] {
            assert!(web_url(value).is_ok(), "{value}");
        }
        for value in [
            "https://?reference=123",
            "https://#details",
            "http://:4590/booking",
            "https://[not-an-ip]/booking",
            "https://booking.example.test:invalid/booking",
            "https://booking.example.test:65536/booking",
            "https:///booking",
            "ftp://booking.example.test/booking",
            "https://booking.example.test/bad path",
        ] {
            assert!(web_url(value).is_err(), "{value}");
        }
    }
    #[test]
    fn dates_require_a_real_calendar_date_and_explicit_zone() {
        for value in ["2026-03-15T09:00:00-07:00", "2024-02-29T09:00:00.123Z"] {
            assert!(datetime(value), "{value}");
        }
        for value in [
            "2026-02-29T09:00:00Z",
            "2026-03-15",
            "2026-03-15T09:00:00",
            "2026-03-15T24:00:00Z",
            "2026-03-15T09:00:00+25:00",
            "雪-03-15T09:00:00Z",
            "+026-03-15T09:00:00Z",
            "2026-+3-15T09:00:00Z",
            "2026-03-15T+9:00:00Z",
            "2026-03-15T09:00:00++7:00",
            "2026-03-15T09:00:00.Z",
            "2026-03-15T09:00:00Zjunk",
            "1",
        ] {
            assert!(!datetime(value), "{value}");
        }
    }
}
