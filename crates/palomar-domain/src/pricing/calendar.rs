//! Account-local billing periods from Meta timezone IDs and the bundled IANA database.
//! No missing or unknown timezone is silently interpreted as UTC.
use super::{Error, Month};
use jiff::Timestamp;

const TIMEZONES: &str = include_str!("timezones.tsv");

/// Resolve the documented numeric ID to its IANA timezone name.
/// Unknown, absent, noncanonical and sentinel IDs have no mapping.
#[must_use]
pub fn timezone_name(id: &str) -> Option<&'static str> {
    TIMEZONES
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(key, name)| (key == id).then_some(name))
}

/// Determine the Gregorian billing month at the delivery instant.
/// # Errors
/// Rejects absent/unknown timezones, out-of-range instants and unsupported years.
pub fn month(timezone_id: Option<&str>, timestamp: u64) -> Result<Month, Error> {
    let name = timezone_id
        .and_then(timezone_name)
        .ok_or(Error::UnknownTimezone)?;
    let seconds = i64::try_from(timestamp).map_err(|_| Error::InvalidMonth)?;
    let instant = Timestamp::from_second(seconds).map_err(|_| Error::InvalidMonth)?;
    let local = instant.in_tz(name).map_err(|_| Error::UnknownTimezone)?;
    Month::new(
        u16::try_from(local.year()).map_err(|_| Error::InvalidMonth)?,
        u8::try_from(local.month()).map_err(|_| Error::InvalidMonth)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::TimeZone;
    fn at(iso: &str) -> u64 {
        u64::try_from(iso.parse::<Timestamp>().unwrap().as_second()).unwrap()
    }
    #[test]
    fn all_documented_zones_resolve_without_ambiguous_name_rewriting() {
        let rows: Vec<_> = TIMEZONES
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        assert_eq!(rows.len(), 591);
        let mut ids = std::collections::BTreeSet::new();
        for (id, name) in rows {
            assert!(ids.insert(id));
            assert!(TimeZone::get(name).is_ok(), "{id}: {name}");
        }
        assert_eq!(timezone_name("36"), Some("America/Blanc-Sablon"));
        assert_eq!(timezone_name("474"), Some("UTC"));
        assert_eq!(timezone_name("370"), Some("Etc/GMT+1"));
        for id in ["0", "592", "9999", "0474", "UTC", " 474"] {
            assert_eq!(timezone_name(id), None);
        }
    }
    #[test]
    fn cutover_and_month_reset_use_account_midnight_with_daylight_saving() {
        for (id, instant, year, month_number) in [
            ("1", "2026-10-01T06:59:59Z", 2026, 9),
            ("1", "2026-10-01T07:00:00Z", 2026, 10),
            ("1", "2026-12-01T07:59:59Z", 2026, 11),
            ("1", "2026-12-01T08:00:00Z", 2026, 12),
            ("474", "2027-01-01T00:00:00Z", 2027, 1),
            ("370", "2027-01-01T00:30:00Z", 2026, 12),
        ] {
            assert_eq!(month(Some(id), at(instant)), Month::new(year, month_number));
        }
        for id in [None, Some("0"), Some("592")] {
            assert_eq!(
                month(id, at("2026-10-01T00:00:00Z")),
                Err(Error::UnknownTimezone)
            );
        }
        assert_eq!(month(Some("474"), u64::MAX), Err(Error::InvalidMonth));
    }
}
