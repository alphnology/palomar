//! Business username format and bounded per-phone change history from Meta's BSUID
//! guide. Comparisons normalize ASCII case while preserving periods/underscores.
//! Only Meta's published forbidden suffix examples are modeled; its private checks
//! and reservation/eligibility systems are not reproduced.

use crate::phone::Registration;
use serde::{Deserialize, Deserializer, Serialize};

/// The documented rolling change window for approved usernames.
pub const WINDOW: u64 = 14 * 86_400;
/// Maximum new approved usernames per number in the rolling window.
pub const CHANGE_LIMIT: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("The business phone number must be registered for API use.")]
    NotRegistered,
    #[error("This username is already used by a phone number in another business portfolio.")]
    Unavailable,
    #[error("Use transfer_action=force_transfer to move a username within this portfolio.")]
    TransferRequired,
    #[error("This phone number has changed usernames twice in the past 14 days.")]
    LimitReached,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Name(String);
impl Name {
    /// Validate the published format rules and return a canonical comparison value.
    ///
    /// # Errors
    /// Rejects malformed names and the forbidden suffix examples Meta publishes.
    pub fn parse(input: &str) -> Result<Self, Error> {
        if !(3..=35).contains(&input.len())
            || !input
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'_'))
            || !input.bytes().any(|ch| ch.is_ascii_alphabetic())
        {
            return Err(Error::Invalid(
                "username must contain 3 to 35 ASCII letters, digits, periods or underscores and at least one letter.",
            ));
        }
        let name = input.to_ascii_lowercase();
        if name.starts_with('.')
            || name.ends_with('.')
            || name.contains("..")
            || name.starts_with("www.")
        {
            return Err(Error::Invalid(
                "username cannot start/end with a period, contain consecutive periods, or start with www.",
            ));
        }
        if name.rsplit_once('.').is_some_and(|(_, suffix)| {
            [
                "com", "org", "net", "int", "edu", "gov", "mil", "arpa", "html", "htm", "txt",
                "xml",
            ]
            .contains(&suffix)
        }) {
            return Err(Error::Invalid(
                "username cannot end with a domain/file suffix listed by Meta.",
            ));
        }
        Ok(Self(name))
    }
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    None,
    Force,
}
impl Transfer {
    /// Parse the optional transfer action (default `none`).
    ///
    /// # Errors
    /// Rejects actions outside `none` and `force_transfer`.
    pub fn parse(input: &str) -> Result<Self, Error> {
        match input {
            "none" => Ok(Self::None),
            "force_transfer" => Ok(Self::Force),
            _ => Err(Error::Invalid(
                "transfer_action must be none or force_transfer.",
            )),
        }
    }
}

/// Internal checkpoint state. Deletion/transfer clear only the current name and
/// retain the bounded history so they cannot bypass the rolling change limit.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    current: Option<Name>,
    changes: Vec<u64>,
}
impl State {
    #[must_use]
    pub fn current(&self) -> Option<&Name> {
        self.current.as_ref()
    }

    /// Assign a new approved username atomically. An unchanged canonical name is a no-op.
    ///
    /// # Errors
    /// Rejects deregistered numbers and a third new name in the rolling window.
    pub fn assign(
        &mut self,
        name: Name,
        registration: Registration,
        now: u64,
    ) -> Result<(), Error> {
        if registration != Registration::Registered {
            return Err(Error::NotRegistered);
        }
        if self.current.as_ref() == Some(&name) {
            return Ok(());
        }
        let mut recent = self
            .changes
            .iter()
            .copied()
            .filter(|changed| now.saturating_sub(*changed) < WINDOW)
            .collect::<Vec<_>>();
        if recent.len() >= CHANGE_LIMIT {
            return Err(Error::LimitReached);
        }
        recent.push(now);
        recent.sort_unstable();
        self.changes = recent;
        self.current = Some(name);
        Ok(())
    }
    /// Delete only the current username, returning whether one existed.
    pub fn clear(&mut self) -> bool {
        self.current.take().is_some()
    }

    /// Check stored history before a checkpoint can replace live state.
    #[must_use]
    pub fn valid(&self, now: u64) -> bool {
        self.changes.len() <= CHANGE_LIMIT
            && (self.current.is_none() || !self.changes.is_empty())
            && self.changes.iter().all(|changed| *changed <= now)
            && self.changes.windows(2).all(|pair| pair[0] <= pair[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn name(value: &str) -> Name {
        Name::parse(value).unwrap()
    }
    #[test]
    fn names_follow_published_rules_and_preserve_punctuation() {
        assert_eq!(name("Acme_SUPPORT").as_str(), "acme_support");
        assert_ne!(name("myid"), name("my.id"));
        assert_ne!(name("my.id"), name("my_id"));
        assert!(Name::parse(&"a".repeat(35)).is_ok());
        for value in [
            "ab",
            "123",
            ".abc",
            "abc.",
            "ab..cd",
            "WWW.acme",
            "acme-support",
            "niño",
            " abc",
        ] {
            assert!(Name::parse(value).is_err(), "{value}");
        }
        assert!(Name::parse(&"a".repeat(36)).is_err());
        for suffix in [
            "com", "org", "net", "int", "edu", "gov", "mil", "arpa", "html", "htm", "txt", "xml",
        ] {
            assert!(Name::parse(&format!("acme.{suffix}")).is_err());
        }
    }
    #[test]
    fn deletion_and_case_only_retries_cannot_evade_the_exact_window() {
        let mut state = State::default();
        assert!(matches!(
            state.assign(name("first"), Registration::Deregistered, 1),
            Err(Error::NotRegistered)
        ));
        state
            .assign(name("first"), Registration::Registered, 1)
            .unwrap();
        state
            .assign(name("FIRST"), Registration::Registered, 2)
            .unwrap();
        assert!(state.clear());
        assert!(!state.clear());
        state
            .assign(name("second"), Registration::Registered, 2)
            .unwrap();
        assert!(matches!(
            state.assign(name("third"), Registration::Registered, WINDOW),
            Err(Error::LimitReached)
        ));
        assert_eq!(state.current().unwrap().as_str(), "second");
        state
            .assign(name("third"), Registration::Registered, WINDOW + 1)
            .unwrap();
        assert!(state.valid(WINDOW + 1));
    }
}
