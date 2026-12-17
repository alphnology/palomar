//! Cloud API Calling settings of a business phone number (`POST/GET /{phone}/settings`).
//!
//! Rules follow Meta's Calling API reference: `status`, `call_icon_visibility`,
//! `call_hours` and `callback_permission_status` may each be updated alone; `call_hours`
//! replaces the previous schedule (an omitted `holiday_schedule` clears it); weekly
//! hours are required, at most two per day, `open_time` before `close_time`, and not
//! overlapping; up to 20 holiday overrides, none in the past. Meta writes times as
//! `HHMM` in its tables and as `HH:MM` in one example, so both are accepted and stored
//! as `HHMM`. Palomar has no time zone database: `timezone_id` is checked for shape
//! only, and "past" holidays are judged against the UTC date with one day of slack.
//! SIP signaling is not emulated; only a bare `sip.status: DISABLED` is accepted,
//! leaving the number's Graph calling configuration unchanged.
//!
//! `call_permission_mode` is stored once set. Enabling the Calling API without a
//! configured mode sets `ALLOW_APPROVED_PERMISSION_ONLY`, the default Meta gives numbers
//! that are not eligible for quality-based business-initiated calling. Palomar does not
//! emulate that model (its eligibility, tiers and permission-free calls), so opting in
//! with `ALLOW_UNLESS_PERMISSION_REVOKED` is rejected.
//!
//! `audio` and `voicemail` are validated in [`audio`].

pub mod audio;

use serde::{Deserialize, Serialize};

use crate::validation::ValidationError;
use audio::{Audio, AudioRequest, CodecChange, Voicemail, VoicemailRequest};

/// Most holiday overrides one schedule can hold.
pub const MAX_HOLIDAYS: usize = 20;
/// Most operating-hour entries one day of the week can hold.
pub const MAX_ENTRIES_PER_DAY: usize = 2;

const SECONDS_PER_DAY: u64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Enabled,
    #[default]
    Disabled,
}

impl Status {
    fn parse(value: &str, error: &'static str) -> Result<Self, ValidationError> {
        match value.to_ascii_uppercase().as_str() {
            "ENABLED" => Ok(Self::Enabled),
            "DISABLED" => Ok(Self::Disabled),
            _ => Err(ValidationError(error)),
        }
    }
}

/// `call_icon_visibility`: `DEFAULT` shows the call button, `DISABLE_ALL` hides every entry point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IconVisibility {
    #[default]
    Default,
    DisableAll,
}

impl IconVisibility {
    fn parse(value: &str) -> Result<Self, ValidationError> {
        // Meta's prose spells the second value "DISABLE ALL".
        match value.to_ascii_uppercase().replace(' ', "_").as_str() {
            "DEFAULT" => Ok(Self::Default),
            "DISABLE_ALL" => Ok(Self::DisableAll),
            _ => Err(ValidationError(
                "call_icon_visibility must be DEFAULT or DISABLE_ALL.",
            )),
        }
    }
}

/// `call_permission_mode`: whether business-initiated calls need an approved call
/// permission. Only `ALLOW_APPROVED_PERMISSION_ONLY` can be set in Palomar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PermissionMode {
    AllowApprovedPermissionOnly,
}

impl PermissionMode {
    fn parse(value: &str) -> Result<Self, ValidationError> {
        match value {
            "ALLOW_APPROVED_PERMISSION_ONLY" => Ok(Self::AllowApprovedPermissionOnly),
            "ALLOW_UNLESS_PERMISSION_REVOKED" => Err(ValidationError(
                "Quality-based business-initiated calling (ALLOW_UNLESS_PERMISSION_REVOKED) is not emulated.",
            )),
            _ => Err(ValidationError(
                "call_permission_mode must be ALLOW_APPROVED_PERMISSION_ONLY or ALLOW_UNLESS_PERMISSION_REVOKED.",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Day {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Day {
    fn parse(value: &str) -> Result<Self, ValidationError> {
        match value {
            "MONDAY" => Ok(Self::Monday),
            "TUESDAY" => Ok(Self::Tuesday),
            "WEDNESDAY" => Ok(Self::Wednesday),
            "THURSDAY" => Ok(Self::Thursday),
            "FRIDAY" => Ok(Self::Friday),
            "SATURDAY" => Ok(Self::Saturday),
            "SUNDAY" => Ok(Self::Sunday),
            _ => Err(ValidationError(
                "day_of_week must be MONDAY, TUESDAY, WEDNESDAY, THURSDAY, FRIDAY, SATURDAY, or SUNDAY.",
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperatingHours {
    pub day_of_week: Day,
    pub open_time: String,
    pub close_time: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holiday {
    pub date: String,
    pub start_time: String,
    pub end_time: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallHours {
    pub status: Status,
    pub timezone_id: String,
    pub weekly_operating_hours: Vec<OperatingHours>,
    #[serde(default)]
    pub holiday_schedule: Vec<Holiday>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallingSettings {
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub call_icon_visibility: IconVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_hours: Option<CallHours>,
    #[serde(default)]
    pub callback_permission_status: Status,
    /// Unset until configured or until the Calling API is first enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_permission_mode: Option<PermissionMode>,
    /// Unset until `audio` is first configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<Audio>,
    /// Unset until `voicemail` is first configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voicemail: Option<Voicemail>,
}

impl CallingSettings {
    /// Whether the Calling API is on for the number.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.status == Status::Enabled
    }

    /// Give an enabled number without a configured mode the default Meta sets when the
    /// Calling API is enabled. Settings saved before the mode existed load through this.
    pub fn default_permission_mode(&mut self) {
        if self.enabled() && self.call_permission_mode.is_none() {
            self.call_permission_mode = Some(PermissionMode::AllowApprovedPermissionOnly);
        }
    }
}

/// The `calling` object of a settings update, before validation.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallingRequest {
    pub status: Option<String>,
    pub call_icon_visibility: Option<String>,
    pub call_hours: Option<CallHoursRequest>,
    pub callback_permission_status: Option<String>,
    pub call_permission_mode: Option<String>,
    pub audio: Option<AudioRequest>,
    pub voicemail: Option<VoicemailRequest>,
    pub sip: Option<SipRequest>,
}

/// Only disabling the already-unsupported SIP transport can be acknowledged.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SipRequest {
    pub status: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallHoursRequest {
    pub status: String,
    pub timezone_id: String,
    pub weekly_operating_hours: Vec<OperatingHoursRequest>,
    #[serde(default)]
    pub holiday_schedule: Vec<HolidayRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperatingHoursRequest {
    pub day_of_week: String,
    pub open_time: String,
    pub close_time: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolidayRequest {
    pub date: String,
    pub start_time: String,
    pub end_time: String,
}

/// A validated change; omitted settings keep their configured values.
#[derive(Debug)]
pub struct CallingPatch {
    status: Option<Status>,
    call_icon_visibility: Option<IconVisibility>,
    call_hours: Option<CallHours>,
    callback_permission_status: Option<Status>,
    call_permission_mode: Option<PermissionMode>,
    audio: Option<CodecChange>,
    voicemail: Option<Voicemail>,
}

impl CallingPatch {
    /// Validate a settings update against Meta's documented rules, at Unix time `now`.
    ///
    /// # Errors
    /// Rejects an empty update, enabling SIP, unknown enum values, opting in to quality-based
    /// calling, and invalid call hours.
    pub fn new(request: CallingRequest, now: u64) -> Result<Self, ValidationError> {
        if request
            .sip
            .as_ref()
            .is_some_and(|sip| sip.status != "DISABLED")
        {
            return Err(ValidationError("SIP calling is not emulated."));
        }
        if request.status.is_none()
            && request.call_icon_visibility.is_none()
            && request.call_hours.is_none()
            && request.callback_permission_status.is_none()
            && request.call_permission_mode.is_none()
            && request.audio.is_none()
            && request.voicemail.is_none()
            && request.sip.is_none()
        {
            return Err(ValidationError(
                "Supply status, call_icon_visibility, call_hours, callback_permission_status, call_permission_mode, audio, or voicemail.",
            ));
        }
        Ok(Self {
            status: request
                .status
                .map(|value| Status::parse(&value, "status must be ENABLED or DISABLED."))
                .transpose()?,
            call_icon_visibility: request
                .call_icon_visibility
                .map(|value| IconVisibility::parse(&value))
                .transpose()?,
            call_hours: request
                .call_hours
                .map(|hours| call_hours(hours, now))
                .transpose()?,
            callback_permission_status: request
                .callback_permission_status
                .map(|value| {
                    Status::parse(
                        &value,
                        "callback_permission_status must be ENABLED or DISABLED.",
                    )
                })
                .transpose()?,
            call_permission_mode: request
                .call_permission_mode
                .map(|value| PermissionMode::parse(&value))
                .transpose()?,
            audio: request.audio.map(audio::codecs).transpose()?,
            voicemail: request.voicemail.map(audio::voicemail).transpose()?,
        })
    }

    /// Whether this validated request only disabled the already-disabled SIP transport.
    #[must_use]
    pub fn is_noop(&self) -> bool {
        self.status.is_none()
            && self.call_icon_visibility.is_none()
            && self.call_hours.is_none()
            && self.callback_permission_status.is_none()
            && self.call_permission_mode.is_none()
            && self.audio.is_none()
            && self.voicemail.is_none()
    }

    /// The voicemail announcement media this update names, for the caller to check
    /// against its media store.
    #[must_use]
    pub fn announcement(&self) -> Option<u64> {
        self.voicemail.as_ref().and_then(Voicemail::announcement)
    }

    pub(crate) fn apply(self, settings: &mut CallingSettings) {
        if let Some(value) = self.status {
            settings.status = value;
        }
        if let Some(value) = self.call_icon_visibility {
            settings.call_icon_visibility = value;
        }
        if let Some(value) = self.call_hours {
            settings.call_hours = Some(value);
        }
        if let Some(value) = self.callback_permission_status {
            settings.callback_permission_status = value;
        }
        if let Some(value) = self.call_permission_mode {
            settings.call_permission_mode = Some(value);
        }
        if let Some(change) = self.audio {
            let audio = settings.audio.get_or_insert_default();
            if let CodecChange::Set(codecs) = change {
                audio.additional_codecs = codecs;
            }
        }
        if let Some(value) = self.voicemail {
            settings.voicemail = Some(value);
        }
        settings.default_permission_mode();
    }
}

fn call_hours(request: CallHoursRequest, now: u64) -> Result<CallHours, ValidationError> {
    let status = Status::parse(
        &request.status,
        "call_hours status must be ENABLED or DISABLED.",
    )?;
    if !valid_timezone(&request.timezone_id) {
        return Err(ValidationError("call_hours timezone_id is invalid."));
    }
    if request.weekly_operating_hours.is_empty() {
        return Err(ValidationError(
            "call_hours weekly_operating_hours cannot be empty.",
        ));
    }
    let mut weekly = request
        .weekly_operating_hours
        .into_iter()
        .map(|entry| {
            let day_of_week = Day::parse(&entry.day_of_week)?;
            let (open_time, close_time) = time_range(&entry.open_time, &entry.close_time)?;
            Ok(OperatingHours {
                day_of_week,
                open_time,
                close_time,
            })
        })
        .collect::<Result<Vec<_>, ValidationError>>()?;
    weekly.sort_by(|left, right| {
        (left.day_of_week, &left.open_time).cmp(&(right.day_of_week, &right.open_time))
    });
    for pair in weekly.windows(2) {
        if pair[0].day_of_week == pair[1].day_of_week && pair[1].open_time < pair[0].close_time {
            return Err(ValidationError(
                "Overlapping schedule in call_hours is not allowed.",
            ));
        }
    }
    for window in weekly.windows(MAX_ENTRIES_PER_DAY + 1) {
        if window
            .iter()
            .all(|entry| entry.day_of_week == window[0].day_of_week)
        {
            return Err(ValidationError(
                "At most 2 weekly_operating_hours entries are allowed per day.",
            ));
        }
    }
    if request.holiday_schedule.len() > MAX_HOLIDAYS {
        return Err(ValidationError(
            "At most 20 holiday_schedule entries are allowed.",
        ));
    }
    // One day of slack: the business's time zone may still be on the previous UTC date.
    let earliest = (now / SECONDS_PER_DAY).saturating_sub(1);
    let holiday_schedule = request
        .holiday_schedule
        .into_iter()
        .map(|entry| {
            let day = epoch_day(&entry.date).ok_or(ValidationError(
                "holiday_schedule date must be a valid YYYY-MM-DD date.",
            ))?;
            if day < earliest {
                return Err(ValidationError(
                    "holiday_schedule cannot contain a past date.",
                ));
            }
            let (start_time, end_time) = time_range(&entry.start_time, &entry.end_time)?;
            Ok(Holiday {
                date: entry.date,
                start_time,
                end_time,
            })
        })
        .collect::<Result<Vec<_>, ValidationError>>()?;
    Ok(CallHours {
        status,
        timezone_id: request.timezone_id,
        weekly_operating_hours: weekly,
        holiday_schedule,
    })
}

/// Normalize a pair of times to `HHMM` and require the first before the second.
fn time_range(start: &str, end: &str) -> Result<(String, String), ValidationError> {
    let start = clock_time(start)?;
    let end = clock_time(end)?;
    if start >= end {
        return Err(ValidationError(
            "An opening time must be before its closing time.",
        ));
    }
    Ok((start, end))
}

fn clock_time(value: &str) -> Result<String, ValidationError> {
    let digits = match value.split_once(':') {
        Some((hours, minutes)) if hours.len() == 2 => format!("{hours}{minutes}"),
        Some(_) => String::new(),
        None => value.to_owned(),
    };
    let valid = digits.len() == 4
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits[..2] < *"24"
        && digits[2..] < *"60";
    if valid {
        Ok(digits)
    } else {
        Err(ValidationError("Times must use the 24-hour HHMM format."))
    }
}

/// An IANA-shaped zone name such as `America/Manaus`, or `UTC`.
fn valid_timezone(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+'))
}

/// Days since 1970-01-01 for a valid `YYYY-MM-DD` date (Howard Hinnant's civil algorithm).
fn epoch_day(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| value.get(range)?.parse::<u64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1970 || day == 0 || day > days_in_month {
        return None;
    }
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year / 400;
    let year_of_era = shifted_year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146_097 + day_of_era).checked_sub(719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-11T00:00:00Z
    const NOW: u64 = 1_796_947_200;

    fn hours(day: &str, open: &str, close: &str) -> OperatingHoursRequest {
        OperatingHoursRequest {
            day_of_week: day.into(),
            open_time: open.into(),
            close_time: close.into(),
        }
    }

    fn holiday(date: &str) -> HolidayRequest {
        HolidayRequest {
            date: date.into(),
            start_time: "0000".into(),
            end_time: "2359".into(),
        }
    }

    fn schedule(
        weekly: Vec<OperatingHoursRequest>,
        holidays: Vec<HolidayRequest>,
    ) -> CallingRequest {
        CallingRequest {
            call_hours: Some(CallHoursRequest {
                status: "ENABLED".into(),
                timezone_id: "America/Manaus".into(),
                weekly_operating_hours: weekly,
                holiday_schedule: holidays,
            }),
            ..CallingRequest::default()
        }
    }

    fn error(request: CallingRequest) -> &'static str {
        CallingPatch::new(request, NOW).unwrap_err().0
    }

    #[test]
    fn epoch_days_match_known_dates() {
        assert_eq!(epoch_day("1970-01-01"), Some(0));
        assert_eq!(epoch_day("2026-12-11"), Some(NOW / SECONDS_PER_DAY));
        assert_eq!(
            epoch_day("2028-02-29"),
            Some(epoch_day("2028-03-01").unwrap() - 1)
        );
        assert_eq!(epoch_day("2027-02-29"), None);
        assert_eq!(epoch_day("2026-13-01"), None);
        assert_eq!(epoch_day("2026-1-01"), None);
    }

    #[test]
    fn statuses_update_alone_and_ignore_case() {
        let mut settings = CallingSettings::default();
        CallingPatch::new(
            CallingRequest {
                status: Some("enabled".into()),
                ..CallingRequest::default()
            },
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        assert!(settings.enabled());
        assert_eq!(settings.callback_permission_status, Status::Disabled);
        CallingPatch::new(
            CallingRequest {
                callback_permission_status: Some("ENABLED".into()),
                call_icon_visibility: Some("DISABLE ALL".into()),
                ..CallingRequest::default()
            },
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        assert!(settings.enabled());
        assert_eq!(settings.callback_permission_status, Status::Enabled);
        assert_eq!(settings.call_icon_visibility, IconVisibility::DisableAll);
    }

    #[test]
    fn call_hours_are_normalized_sorted_and_replaced() {
        let mut settings = CallingSettings::default();
        CallingPatch::new(
            schedule(
                vec![
                    hours("TUESDAY", "01:08", "10:20"),
                    hours("MONDAY", "1300", "1700"),
                    hours("MONDAY", "0400", "1020"),
                ],
                vec![holiday("2027-01-01")],
            ),
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        let call_hours = settings.call_hours.clone().unwrap();
        let times: Vec<_> = call_hours
            .weekly_operating_hours
            .iter()
            .map(|entry| (entry.day_of_week, entry.open_time.as_str()))
            .collect();
        assert_eq!(
            times,
            [
                (Day::Monday, "0400"),
                (Day::Monday, "1300"),
                (Day::Tuesday, "0108")
            ]
        );
        assert_eq!(call_hours.holiday_schedule.len(), 1);
        CallingPatch::new(schedule(vec![hours("FRIDAY", "0900", "1700")], vec![]), NOW)
            .unwrap()
            .apply(&mut settings);
        let replaced = settings.call_hours.unwrap();
        assert_eq!(replaced.weekly_operating_hours.len(), 1);
        assert!(replaced.holiday_schedule.is_empty());
    }

    #[test]
    fn documented_call_hours_errors_are_rejected() {
        assert_eq!(
            error(schedule(vec![], vec![])),
            "call_hours weekly_operating_hours cannot be empty."
        );
        assert_eq!(
            error(schedule(
                vec![
                    hours("MONDAY", "0900", "1200"),
                    hours("MONDAY", "1100", "1400")
                ],
                vec![]
            )),
            "Overlapping schedule in call_hours is not allowed."
        );
        assert_eq!(
            error(schedule(
                vec![
                    hours("MONDAY", "0100", "0200"),
                    hours("MONDAY", "0300", "0400"),
                    hours("MONDAY", "0500", "0600"),
                ],
                vec![]
            )),
            "At most 2 weekly_operating_hours entries are allowed per day."
        );
        assert_eq!(
            error(schedule(vec![hours("MONDAY", "1200", "0900")], vec![])),
            "An opening time must be before its closing time."
        );
        assert_eq!(
            error(schedule(vec![hours("MONDAY", "2400", "2459")], vec![])),
            "Times must use the 24-hour HHMM format."
        );
        assert_eq!(
            error(schedule(
                vec![hours("MONDAY", "0900", "1700")],
                vec![holiday("2026-12-01")]
            )),
            "holiday_schedule cannot contain a past date."
        );
        assert_eq!(
            error(schedule(
                vec![hours("MONDAY", "0900", "1700")],
                vec![holiday("2026/12/25")]
            )),
            "holiday_schedule date must be a valid YYYY-MM-DD date."
        );
        assert_eq!(
            error(schedule(
                vec![hours("MONDAY", "0900", "1700")],
                (0..21).map(|_| holiday("2027-01-01")).collect()
            )),
            "At most 20 holiday_schedule entries are allowed."
        );
    }

    #[test]
    fn yesterday_is_allowed_for_time_zones_behind_utc() {
        assert!(
            CallingPatch::new(
                schedule(
                    vec![hours("MONDAY", "0900", "1700")],
                    vec![holiday("2026-12-10")]
                ),
                NOW
            )
            .is_ok()
        );
    }

    fn mode(value: &str) -> CallingRequest {
        CallingRequest {
            call_permission_mode: Some(value.into()),
            ..CallingRequest::default()
        }
    }

    #[test]
    fn enabling_calling_sets_the_default_permission_mode() {
        let mut settings = CallingSettings::default();
        CallingPatch::new(
            CallingRequest {
                callback_permission_status: Some("ENABLED".into()),
                ..CallingRequest::default()
            },
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        assert_eq!(settings.call_permission_mode, None);
        CallingPatch::new(
            CallingRequest {
                status: Some("ENABLED".into()),
                ..CallingRequest::default()
            },
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        assert_eq!(
            settings.call_permission_mode,
            Some(PermissionMode::AllowApprovedPermissionOnly)
        );
        CallingPatch::new(
            CallingRequest {
                status: Some("DISABLED".into()),
                ..CallingRequest::default()
            },
            NOW,
        )
        .unwrap()
        .apply(&mut settings);
        assert_eq!(
            settings.call_permission_mode,
            Some(PermissionMode::AllowApprovedPermissionOnly)
        );
    }

    #[test]
    fn the_mode_can_be_set_alone_while_calling_is_off() {
        let mut settings = CallingSettings::default();
        CallingPatch::new(mode("ALLOW_APPROVED_PERMISSION_ONLY"), NOW)
            .unwrap()
            .apply(&mut settings);
        assert!(!settings.enabled());
        assert_eq!(
            settings.call_permission_mode,
            Some(PermissionMode::AllowApprovedPermissionOnly)
        );
    }

    #[test]
    fn quality_based_calling_and_unknown_modes_are_rejected() {
        assert_eq!(
            error(mode("ALLOW_UNLESS_PERMISSION_REVOKED")),
            "Quality-based business-initiated calling (ALLOW_UNLESS_PERMISSION_REVOKED) is not emulated."
        );
        for value in ["allow_approved_permission_only", "ALWAYS", ""] {
            assert_eq!(
                error(mode(value)),
                "call_permission_mode must be ALLOW_APPROVED_PERMISSION_ONLY or ALLOW_UNLESS_PERMISSION_REVOKED."
            );
        }
    }

    #[test]
    fn empty_updates_unknown_values_and_sip_are_rejected() {
        assert_eq!(
            error(CallingRequest::default()),
            "Supply status, call_icon_visibility, call_hours, callback_permission_status, call_permission_mode, audio, or voicemail."
        );
        assert_eq!(
            error(CallingRequest {
                status: Some("ON".into()),
                ..CallingRequest::default()
            }),
            "status must be ENABLED or DISABLED."
        );
        assert_eq!(
            error(CallingRequest {
                status: Some("ENABLED".into()),
                sip: Some(SipRequest {
                    status: "ENABLED".into()
                }),
                ..CallingRequest::default()
            }),
            "SIP calling is not emulated."
        );
    }

    #[test]
    fn disabling_sip_preserves_graph_calling_and_rejects_server_configuration() {
        let mut settings = CallingSettings::default();
        patched(&mut settings, r#"{"status":"ENABLED"}"#);
        let before = settings.clone();
        let patch = CallingPatch::new(json(r#"{"sip":{"status":"DISABLED"}}"#), NOW).unwrap();
        assert!(patch.is_noop());
        patch.apply(&mut settings);
        assert_eq!(settings, before);
        let patch = CallingPatch::new(
            json(r#"{"sip":{"status":"DISABLED"},"call_icon_visibility":"DISABLE_ALL"}"#),
            NOW,
        )
        .unwrap();
        assert!(!patch.is_noop());
        patch.apply(&mut settings);
        assert!(settings.enabled());
        assert_eq!(settings.call_icon_visibility, IconVisibility::DisableAll);
        for sip in [
            r#"{"status":"DISABLED","servers":[]}"#,
            r#"{"status":"DISABLED","webhook_delivery":"DISABLED"}"#,
            r"{}",
        ] {
            assert!(
                serde_json::from_str::<CallingRequest>(&format!(r#"{{"sip":{sip}}}"#)).is_err()
            );
        }
        assert!(CallingPatch::new(json(r#"{"sip":{"status":"disabled"}}"#), NOW).is_err());
    }

    fn json(body: &str) -> CallingRequest {
        serde_json::from_str(body).unwrap()
    }

    fn patched(settings: &mut CallingSettings, body: &str) {
        CallingPatch::new(json(body), NOW).unwrap().apply(settings);
    }

    #[test]
    fn codecs_are_stored_deduplicated_and_cleared() {
        use audio::Codec;
        let mut settings = CallingSettings::default();
        patched(&mut settings, r#"{"status":"ENABLED"}"#);
        patched(
            &mut settings,
            r#"{"audio":{"additional_codecs":["PCMU","PCMA","PCMU"]}}"#,
        );
        assert!(settings.enabled());
        assert_eq!(
            settings.audio.as_ref().unwrap().additional_codecs,
            [Codec::Pcmu, Codec::Pcma]
        );
        patched(&mut settings, r#"{"audio":{}}"#);
        assert_eq!(settings.audio.as_ref().unwrap().additional_codecs.len(), 2);
        patched(&mut settings, r#"{"audio":{"additional_codecs":[]}}"#);
        assert_eq!(settings.audio, Some(Audio::default()));
        for codec in ["OPUS", "G722", "pcma"] {
            assert_eq!(
                error(json(&format!(
                    r#"{{"audio":{{"additional_codecs":["{codec}"]}}}}"#
                ))),
                "audio additional_codecs accepts PCMA and PCMU."
            );
        }
    }

    #[test]
    fn voicemail_is_validated_and_replaced() {
        let mut settings = CallingSettings::default();
        let enabled = r#"{"voicemail":{"status":"ENABLED","triggers":["REJECT","TIMEOUT"],
            "audio":{"default":{"announcement_media_id":"2000000000000001","timeout_seconds":30}}}}"#;
        let patch = CallingPatch::new(json(enabled), NOW).unwrap();
        assert_eq!(patch.announcement(), Some(2_000_000_000_000_001));
        patch.apply(&mut settings);
        let voicemail = settings.voicemail.clone().unwrap();
        assert_eq!(voicemail.status, Status::Enabled);
        assert_eq!(voicemail.triggers.len(), 2);
        assert_eq!(
            voicemail.audio.unwrap().default.timeout_seconds,
            Some(audio::MAX_TIMEOUT_SECONDS)
        );
        patched(&mut settings, r#"{"voicemail":{"status":"DISABLED"}}"#);
        let disabled = settings.voicemail.clone().unwrap();
        assert!(disabled.triggers.is_empty() && disabled.audio.is_none());
        assert_eq!(settings.status, Status::Disabled);
        // Meta disables a TIMEOUT trigger that has no timeout instead of refusing it.
        patched(
            &mut settings,
            r#"{"voicemail":{"status":"ENABLED","triggers":["TIMEOUT"],
                "audio":{"default":{"announcement_media_id":7,"timeout_seconds":0}}}}"#,
        );
        patched(
            &mut settings,
            r#"{"voicemail":{"status":"ENABLED","triggers":["TIMEOUT"],
                "audio":{"default":{"announcement_media_id":7}}}}"#,
        );
        assert_eq!(settings.voicemail.unwrap().announcement(), Some(7));
    }

    #[test]
    fn incomplete_voicemail_settings_are_rejected() {
        let cases = [
            (
                r#"{"status":"ENABLED","audio":{"default":{"announcement_media_id":7}}}"#,
                "voicemail triggers needs at least one trigger when voicemail is ENABLED.",
            ),
            (
                r#"{"status":"ENABLED","triggers":[],"audio":{"default":{"announcement_media_id":7}}}"#,
                "voicemail triggers needs at least one trigger when voicemail is ENABLED.",
            ),
            (
                r#"{"status":"ENABLED","triggers":["REJECT"]}"#,
                "voicemail audio.default.announcement_media_id is required when voicemail is ENABLED.",
            ),
            (
                r#"{"status":"ENABLED","triggers":["REJECT"],"audio":{"default":{}}}"#,
                "voicemail audio.default.announcement_media_id is required when voicemail is ENABLED.",
            ),
            (
                r#"{"status":"ENABLED","triggers":["HANGUP"]}"#,
                "voicemail triggers accepts REJECT and TIMEOUT.",
            ),
            (
                r#"{"status":"ON"}"#,
                "voicemail status must be ENABLED or DISABLED.",
            ),
            (
                r#"{"status":"DISABLED","audio":{"default":{"announcement_media_id":"abc"}}}"#,
                "voicemail announcement_media_id must be a media ID.",
            ),
        ];
        for (voicemail, message) in cases {
            assert_eq!(
                error(json(&format!(r#"{{"voicemail":{voicemail}}}"#))),
                message
            );
        }
        for seconds in [-1, 31] {
            assert_eq!(
                error(json(&format!(
                    r#"{{"voicemail":{{"status":"ENABLED","triggers":["TIMEOUT"],
                        "audio":{{"default":{{"announcement_media_id":7,"timeout_seconds":{seconds}}}}}}}}}"#
                ))),
                "voicemail timeout_seconds must be between 0 and 30."
            );
        }
    }
}
