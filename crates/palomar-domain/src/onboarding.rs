//! Sourced signup session versions and bounded one-use grants, independent of HTTP/OAuth errors.

pub mod events;

use serde::Serialize;
use std::{collections::BTreeMap, fmt};

pub const CODE_LIFETIME_SECONDS: u64 = 300;
pub const MAX_CODES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V4,
    V5,
}
impl Version {
    /// Recognize explicit stable/preview selectors, including retired versions.
    /// Use [`Self::launch`] for Meta's missing/invalid-selector fallback.
    #[must_use]
    pub fn requested(value: &str) -> Option<Self> {
        match value {
            "v2" | "v3" | "v2-public-preview" | "v3-public-preview" | "v4"
            | "v4-public-preview" => Some(Self::V4),
            "v5" | "v5-public-preview" => Some(Self::V5),
            _ => None,
        }
    }
    /// Missing, invalid and retired launch versions are served as v4 by Meta.
    #[must_use]
    pub fn launch(value: Option<&str>) -> Self {
        value.and_then(Self::requested).unwrap_or(Self::V4)
    }
    #[must_use]
    pub const fn session_info_version(self) -> u8 {
        match self {
            Self::V4 => 3,
            Self::V5 => 5,
        }
    }
    #[must_use]
    pub const fn business_app_enabled(self, choice: BusinessAppChoice) -> bool {
        match choice {
            BusinessAppChoice::Enabled => true,
            BusinessAppChoice::Disabled => false,
            BusinessAppChoice::Default => matches!(self, Self::V5),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusinessAppChoice {
    Default,
    Enabled,
    Disabled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    Cloud,
    BusinessApp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assets {
    pub business_id: String,
    pub waba_id: String,
    pub phone_number_id: String,
}
impl Assets {
    fn valid(&self) -> bool {
        [&self.business_id, &self.waba_id, &self.phone_number_id]
            .into_iter()
            .all(|value| identifier(value))
    }
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
enum FinishData {
    V4 {
        phone_number_id: String,
        waba_id: String,
        business_id: String,
        dataset_ids: Vec<String>,
    },
    V5 {
        phone_number_id: String,
        is_on_biz_app: bool,
        messaging_account_ids: Vec<String>,
        primary_waac_ids: Vec<String>,
        page_ids: Vec<String>,
        catalog_ids: Vec<String>,
        dataset_ids: Vec<String>,
        business_id: String,
        instagram_account_ids: Vec<String>,
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct FinishEvent {
    data: FinishData,
    #[serde(rename = "type")]
    kind: &'static str,
    event: &'static str,
}
impl FinishEvent {
    /// Build the WhatsApp-only finish event. No WAAC IDs are invented before the Graph API exposes them.
    /// # Errors
    /// Rejects empty or unbounded local fixture identifiers. Ownership is checked by the future adapter.
    pub fn new(version: Version, assets: Assets, account: AccountKind) -> Result<Self, Error> {
        if !assets.valid() {
            return Err(Error::InvalidAssets);
        }
        let data = match version {
            Version::V4 => FinishData::V4 {
                phone_number_id: assets.phone_number_id,
                waba_id: assets.waba_id,
                business_id: assets.business_id,
                dataset_ids: Vec::new(),
            },
            Version::V5 => FinishData::V5 {
                phone_number_id: assets.phone_number_id,
                is_on_biz_app: account == AccountKind::BusinessApp,
                messaging_account_ids: vec![assets.waba_id],
                primary_waac_ids: Vec::new(),
                page_ids: Vec::new(),
                catalog_ids: Vec::new(),
                dataset_ids: Vec::new(),
                business_id: assets.business_id,
                instagram_account_ids: Vec::new(),
            },
        };
        Ok(Self {
            data,
            kind: "WA_EMBEDDED_SIGNUP",
            event: match account {
                AccountKind::Cloud => "FINISH",
                AccountKind::BusinessApp => "FINISH_WHATSAPP_BUSINESS_APP_ONBOARDING",
            },
        })
    }
}

/// Adapter-computed SHA-256 digest; raw authorization codes never enter this store.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CodeDigest([u8; 32]);
impl CodeDigest {
    #[must_use]
    pub const fn from_sha256(value: [u8; 32]) -> Self {
        Self(value)
    }
}
impl fmt::Debug for CodeDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CodeDigest([redacted])")
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub app_id: String,
    pub assets: Assets,
}
struct Entry {
    grant: Grant,
    issued_at: u64,
    expires_at: u64,
    consumed: bool,
}
#[derive(Default)]
pub struct Grants {
    entries: BTreeMap<CodeDigest, Entry>,
    last_time: Option<u64>,
}
impl fmt::Debug for Grants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Grants")
            .field("count", &self.entries.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid local asset identifier.")]
    InvalidAssets,
    #[error("Authorization code is already registered.")]
    Duplicate,
    #[error("Authorization code capacity reached.")]
    Capacity,
    #[error("Authorization code is unavailable or already used.")]
    Unavailable,
    #[error("Authorization code belongs to another app.")]
    WrongApp,
    #[error("Authorization code expired.")]
    Expired,
    #[error("Invalid authorization clock.")]
    Clock,
}
impl Grants {
    /// Inspect a live grant without consuming it so adapters can validate current
    /// asset ownership and capacity before atomically issuing a credential.
    /// # Errors
    /// Rejects unavailable, used, foreign, expired or clock-regressed grants.
    pub fn inspect(&mut self, digest: CodeDigest, app_id: &str, now: u64) -> Result<&Grant, Error> {
        // Observing expiry must not make a code usable after a clock rewind.
        self.observe(now)?;
        let entry = self.entries.get(&digest).ok_or(Error::Unavailable)?;
        if entry.consumed {
            return Err(Error::Unavailable);
        }
        if entry.grant.app_id != app_id {
            return Err(Error::WrongApp);
        }
        if now < entry.issued_at {
            return Err(Error::Clock);
        }
        if now >= entry.expires_at {
            return Err(Error::Expired);
        }
        Ok(&entry.grant)
    }

    fn observe(&mut self, now: u64) -> Result<(), Error> {
        if self.last_time.is_some_and(|last| now < last) {
            return Err(Error::Clock);
        }
        self.last_time = Some(now);
        Ok(())
    }
    /// Register an adapter-generated code hash for exactly five minutes.
    /// # Errors
    /// Returns local typed errors; these are deliberately not native OAuth error contracts.
    pub fn issue(&mut self, digest: CodeDigest, grant: Grant, now: u64) -> Result<(), Error> {
        if !identifier(&grant.app_id) || !grant.assets.valid() {
            return Err(Error::InvalidAssets);
        }
        let expires_at = now.checked_add(CODE_LIFETIME_SECONDS).ok_or(Error::Clock)?;
        self.observe(now)?;
        self.entries.retain(|_, entry| now < entry.expires_at);
        if self.entries.contains_key(&digest) {
            return Err(Error::Duplicate);
        }
        if self.entries.len() == MAX_CODES {
            return Err(Error::Capacity);
        }
        self.entries.insert(
            digest,
            Entry {
                grant,
                issued_at: now,
                expires_at,
                consumed: false,
            },
        );
        Ok(())
    }
    /// Consume once, only after the adapter has authenticated the app's credentials.
    /// # Errors
    /// A wrong app or invalid clock does not consume the grant. Expired grants cannot be redeemed.
    pub fn redeem(&mut self, digest: CodeDigest, app_id: &str, now: u64) -> Result<Grant, Error> {
        self.observe(now)?;
        let entry = self.entries.get_mut(&digest).ok_or(Error::Unavailable)?;
        if entry.consumed {
            return Err(Error::Unavailable);
        }
        if entry.grant.app_id != app_id {
            return Err(Error::WrongApp);
        }
        if now < entry.issued_at {
            return Err(Error::Clock);
        }
        if now >= entry.expires_at {
            return Err(Error::Expired);
        }
        let grant = entry.grant.clone();
        entry.consumed = true;
        Ok(grant)
    }
    /// Invalidate outstanding grants when an owned account is removed.
    pub fn revoke_waba(&mut self, waba_id: &str) {
        self.entries
            .retain(|_, entry| entry.grant.assets.waba_id != waba_id);
    }
    /// Reset/restore must revoke all ephemeral codes.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.last_time = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn assets() -> Assets {
        Assets {
            business_id: "1000000000000002".into(),
            waba_id: "1000000000000101".into(),
            phone_number_id: "1000000000000201".into(),
        }
    }
    fn grant() -> Grant {
        Grant {
            app_id: "1000000000000001".into(),
            assets: assets(),
        }
    }
    fn code(n: u8) -> CodeDigest {
        CodeDigest::from_sha256([n; 32])
    }
    #[test]
    fn versions_and_business_app_defaults_follow_current_primary_contracts() {
        for version in [
            "v2",
            "v3",
            "v2-public-preview",
            "v3-public-preview",
            "v4",
            "v4-public-preview",
        ] {
            assert_eq!(Version::requested(version), Some(Version::V4));
            assert_eq!(Version::launch(Some(version)), Version::V4);
        }
        for version in ["v5", "v5-public-preview"] {
            assert_eq!(Version::requested(version), Some(Version::V5));
            assert_eq!(Version::launch(Some(version)), Version::V5);
        }
        assert_eq!(Version::requested("v6"), None);
        assert_eq!(Version::requested(""), None);
        for version in [None, Some(""), Some("v6"), Some("invalid")] {
            assert_eq!(Version::launch(version), Version::V4);
        }
        assert_eq!(Version::V4.session_info_version(), 3);
        assert_eq!(Version::V5.session_info_version(), 5);
        assert!(!Version::V4.business_app_enabled(BusinessAppChoice::Default));
        assert!(Version::V5.business_app_enabled(BusinessAppChoice::Default));
        assert!(!Version::V5.business_app_enabled(BusinessAppChoice::Disabled));
    }
    #[test]
    fn v5_finish_matches_the_documented_messaging_account_shape_without_inventing_waacs() {
        let value = serde_json::to_value(
            FinishEvent::new(Version::V5, assets(), AccountKind::BusinessApp).unwrap(),
        )
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"data":{"phone_number_id":"1000000000000201","is_on_biz_app":true,"messaging_account_ids":["1000000000000101"],"primary_waac_ids":[],"page_ids":[],"catalog_ids":[],"dataset_ids":[],"business_id":"1000000000000002","instagram_account_ids":[]},"type":"WA_EMBEDDED_SIGNUP","event":"FINISH_WHATSAPP_BUSINESS_APP_ONBOARDING"})
        );
    }
    #[test]
    fn v4_finish_keeps_waba_id_and_cloud_finish_event() {
        let value = serde_json::to_value(
            FinishEvent::new(Version::V4, assets(), AccountKind::Cloud).unwrap(),
        )
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"data":{"phone_number_id":"1000000000000201","waba_id":"1000000000000101","business_id":"1000000000000002","dataset_ids":[]},"type":"WA_EMBEDDED_SIGNUP","event":"FINISH"})
        );
    }
    #[test]
    fn codes_are_single_use_and_wrong_apps_do_not_consume_them() {
        let mut store = Grants::default();
        store.issue(code(1), grant(), 100).unwrap();
        assert_eq!(store.redeem(code(1), "other", 101), Err(Error::WrongApp));
        assert_eq!(store.redeem(code(1), &grant().app_id, 101), Ok(grant()));
        assert_eq!(store.issue(code(1), grant(), 102), Err(Error::Duplicate));
        assert_eq!(
            store.redeem(code(1), &grant().app_id, 102),
            Err(Error::Unavailable)
        );
    }
    #[test]
    fn expiry_is_exact_and_clock_rewind_or_overflow_is_explicit() {
        let mut store = Grants::default();
        store.issue(code(1), grant(), 100).unwrap();
        assert_eq!(
            store.redeem(code(1), &grant().app_id, 99),
            Err(Error::Clock)
        );
        assert_eq!(
            store.redeem(code(1), &grant().app_id, 400),
            Err(Error::Expired)
        );
        assert_eq!(store.issue(code(2), grant(), u64::MAX), Err(Error::Clock));
        assert_eq!(
            store.redeem(code(1), &grant().app_id, 399),
            Err(Error::Clock)
        );
    }
    #[test]
    fn capacity_duplicates_expired_cleanup_and_reset_are_bounded() {
        let mut store = Grants::default();
        for n in 0..64 {
            store.issue(code(n), grant(), 100).unwrap();
        }
        assert_eq!(store.issue(code(1), grant(), 100), Err(Error::Duplicate));
        assert_eq!(store.issue(code(64), grant(), 100), Err(Error::Capacity));
        store.issue(code(64), grant(), 400).unwrap();
        store.clear();
        assert_eq!(
            store.redeem(code(64), &grant().app_id, 401),
            Err(Error::Unavailable)
        );
    }
    #[test]
    fn revocation_and_invalid_assets_never_create_usable_grants() {
        let mut store = Grants::default();
        store.issue(code(1), grant(), 100).unwrap();
        store.revoke_waba(&grant().assets.waba_id);
        assert_eq!(
            store.redeem(code(1), &grant().app_id, 101),
            Err(Error::Unavailable)
        );
        let mut bad = grant();
        bad.assets.phone_number_id.clear();
        assert_eq!(store.issue(code(2), bad, 100), Err(Error::InvalidAssets));
        assert!(!format!("{store:?}").contains("1000000000000101"));
        assert_eq!(format!("{:?}", code(1)), "CodeDigest([redacted])");
    }
    #[test]
    fn inspection_preserves_live_codes_and_observed_expiry_prevents_rewind() {
        let mut store = Grants::default();
        let grant = grant();
        store.issue(code(1), grant.clone(), 100).unwrap();
        assert_eq!(store.inspect(code(1), "wrong", 101), Err(Error::WrongApp));
        assert_eq!(store.inspect(code(1), &grant.app_id, 101), Ok(&grant));
        assert_eq!(store.redeem(code(1), &grant.app_id, 101), Ok(grant.clone()));
        assert_eq!(
            store.inspect(code(1), &grant.app_id, 101),
            Err(Error::Unavailable)
        );
        store.issue(code(2), grant.clone(), 101).unwrap();
        assert_eq!(
            store.inspect(code(2), &grant.app_id, 401),
            Err(Error::Expired)
        );
        assert_eq!(
            store.inspect(code(2), &grant.app_id, 400),
            Err(Error::Clock)
        );
    }
}
