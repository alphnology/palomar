//! Portfolio-wide rolling delivered-recipient accounting, without guessed native refusal errors.
//!
//! The adapter validates portfolio ownership and resolves recipients to canonical phone numbers.
//! Admission is a local preview. Delivered observations record truth even above the allowance.

use crate::messages::MessageStatus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const WINDOW_SECONDS: u64 = 24 * 60 * 60;
pub const MAX_PORTFOLIOS: usize = 16;
/// Local storage bound, independent of Meta's configured allowance.
pub const MAX_RECEIPTS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Allowance {
    Default250,
    TwoThousand,
    TenThousand,
    HundredThousand,
    Unlimited,
}
impl Allowance {
    /// Local numeric fixture; enum spelling is not a native Graph field value.
    #[must_use]
    pub const fn recipients(self) -> Option<usize> {
        match self {
            Self::Default250 => Some(250),
            Self::TwoThousand => Some(2000),
            Self::TenThousand => Some(10_000),
            Self::HundredThousand => Some(100_000),
            Self::Unlimited => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Exempt,
    ExistingRecipient,
    Available,
    Exhausted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid local portfolio, message or canonical recipient identifier.")]
    Identifier,
    #[error("Portfolio has no configured allowance fixture.")]
    UnknownPortfolio,
    #[error("Local accounting storage capacity reached; this is not a Meta quota error.")]
    Capacity,
    #[error("Observation time is invalid or rewound.")]
    Clock,
    #[error("Message receipt conflicts with the retained delivery observation.")]
    Conflict,
    #[error("Invalid accounting snapshot.")]
    Snapshot,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    message_id: String,
    recipient: String,
    delivered_at: u64,
    outside_service_window: bool,
}
#[derive(Clone, Debug)]
struct Portfolio {
    allowance: Allowance,
    receipts: BTreeMap<String, Receipt>,
}
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    portfolios: BTreeMap<String, Portfolio>,
    last_time: u64,
}
/// Local persistence representation; it is never emitted by the native Graph API.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    last_time: u64,
    portfolios: Vec<PortfolioSnapshot>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortfolioSnapshot {
    id: String,
    allowance: Allowance,
    receipts: Vec<Receipt>,
}
#[derive(Clone, Copy, Debug)]
pub struct Observation<'a> {
    pub portfolio: &'a str,
    pub message_id: &'a str,
    pub recipient: &'a str,
    pub status: MessageStatus,
    pub delivered_at: u64,
    pub outside_service_window: bool,
}
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}
fn valid_recipient(value: &str) -> bool {
    !value.is_empty() && value.len() <= 15 && value.bytes().all(|b| b.is_ascii_digit())
}
fn active(at: u64, now: u64) -> bool {
    now.saturating_sub(at) < WINDOW_SECONDS
}
impl Ledger {
    /// Set an explicit local allowance fixture without discarding retained usage.
    /// # Errors
    /// Refuses malformed portfolio IDs and local portfolio capacity exhaustion.
    pub fn configure(&mut self, portfolio: &str, allowance: Allowance) -> Result<(), Error> {
        if !valid_id(portfolio) {
            return Err(Error::Identifier);
        }
        if let Some(existing) = self.portfolios.get_mut(portfolio) {
            existing.allowance = allowance;
        } else {
            if self.portfolios.len() == MAX_PORTFOLIOS {
                return Err(Error::Capacity);
            }
            self.portfolios.insert(
                portfolio.into(),
                Portfolio {
                    allowance,
                    receipts: BTreeMap::new(),
                },
            );
        }
        Ok(())
    }
    fn advance(&mut self, now: u64) -> Result<(), Error> {
        if now < self.last_time {
            return Err(Error::Clock);
        }
        self.last_time = now;
        for portfolio in self.portfolios.values_mut() {
            portfolio
                .receipts
                .retain(|_, receipt| active(receipt.delivered_at, now));
        }
        Ok(())
    }
    /// Observe only actual delivery transitions. Accepted, sent, read, played and failed
    /// transitions do not create accounting receipts. The adapter supplies delivery time.
    /// # Errors
    /// Refuses conflicting replay, bad time/IDs, unconfigured owners and local storage overflow.
    pub fn observe(&mut self, event: Observation<'_>, now: u64) -> Result<bool, Error> {
        if !valid_id(event.message_id) || !valid_recipient(event.recipient) {
            return Err(Error::Identifier);
        }
        if !self.portfolios.contains_key(event.portfolio) {
            return Err(Error::UnknownPortfolio);
        }
        if event.delivered_at > now || now < self.last_time {
            return Err(Error::Clock);
        }
        if event.status != MessageStatus::Delivered {
            return Ok(false);
        }
        let receipt = Receipt {
            message_id: event.message_id.into(),
            recipient: event.recipient.into(),
            delivered_at: event.delivered_at,
            outside_service_window: event.outside_service_window,
        };
        if let Some(existing) = self.portfolios[event.portfolio]
            .receipts
            .get(event.message_id)
        {
            if *existing != receipt {
                return Err(Error::Conflict);
            }
            self.advance(now)?;
            return Ok(false);
        }
        self.advance(now)?;
        if !active(event.delivered_at, now) {
            return Ok(false);
        }
        if self
            .portfolios
            .values()
            .map(|p| p.receipts.len())
            .sum::<usize>()
            >= MAX_RECEIPTS
        {
            return Err(Error::Capacity);
        }
        self.portfolios
            .get_mut(event.portfolio)
            .ok_or(Error::UnknownPortfolio)?
            .receipts
            .insert(event.message_id.into(), receipt);
        Ok(true)
    }
    /// Count unique phone recipients delivered outside the service window in the last 24h.
    /// # Errors
    /// Refuses an unknown owner or clock rewind.
    pub fn usage(&mut self, portfolio: &str, now: u64) -> Result<usize, Error> {
        if !self.portfolios.contains_key(portfolio) {
            return Err(Error::UnknownPortfolio);
        }
        self.advance(now)?;
        Ok(self.portfolios[portfolio]
            .receipts
            .values()
            .filter(|receipt| receipt.outside_service_window)
            .map(|receipt| &receipt.recipient)
            .collect::<BTreeSet<_>>()
            .len())
    }
    /// Preview local allowance; do not map this result to an unsourced native API error.
    /// # Errors
    /// Refuses invalid recipients, unknown owners and clock rewind.
    pub fn admission(
        &mut self,
        portfolio: &str,
        recipient: &str,
        outside_service_window: bool,
        now: u64,
    ) -> Result<Admission, Error> {
        if !valid_recipient(recipient) {
            return Err(Error::Identifier);
        }
        let usage = self.usage(portfolio, now)?;
        let state = &self.portfolios[portfolio];
        Ok(if !outside_service_window {
            Admission::Exempt
        } else if state
            .receipts
            .values()
            .any(|r| r.outside_service_window && r.recipient == recipient)
        {
            Admission::ExistingRecipient
        } else if state
            .allowance
            .recipients()
            .is_some_and(|limit| usage >= limit)
        {
            Admission::Exhausted
        } else {
            Admission::Available
        })
    }
    /// Owners retained by the local ledger, for adapter ownership validation.
    pub fn portfolio_ids(&self) -> impl Iterator<Item = &str> {
        self.portfolios.keys().map(String::as_str)
    }

    /// Forget an owner when its business portfolio is removed.
    pub fn remove(&mut self, portfolio: &str) {
        self.portfolios.remove(portfolio);
    }
    /// Reset clears both fixtures and accounting observations.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            last_time: self.last_time,
            portfolios: self
                .portfolios
                .iter()
                .map(|(id, p)| PortfolioSnapshot {
                    id: id.clone(),
                    allowance: p.allowance,
                    receipts: p.receipts.values().cloned().collect(),
                })
                .collect(),
        }
    }
    /// Restore bounded receipts without replaying a send or delivery. The adapter validates
    /// the returned portfolio IDs against its current ownership graph before installation.
    /// # Errors
    /// Rejects invalid IDs, duplicate owners/receipts, future timestamps, bounds and clock rewind.
    pub fn restore(snapshot: Snapshot, now: u64) -> Result<Self, Error> {
        if now < snapshot.last_time {
            return Err(Error::Clock);
        }
        if snapshot.portfolios.len() > MAX_PORTFOLIOS
            || snapshot
                .portfolios
                .iter()
                .map(|p| p.receipts.len())
                .sum::<usize>()
                > MAX_RECEIPTS
        {
            return Err(Error::Capacity);
        }
        let mut ledger = Self {
            portfolios: BTreeMap::new(),
            last_time: snapshot.last_time,
        };
        for p in snapshot.portfolios {
            if !valid_id(&p.id) || ledger.portfolios.contains_key(&p.id) {
                return Err(Error::Snapshot);
            }
            let mut receipts = BTreeMap::new();
            for receipt in p.receipts {
                if !valid_id(&receipt.message_id)
                    || !valid_recipient(&receipt.recipient)
                    || receipt.delivered_at > snapshot.last_time
                    || receipts
                        .insert(receipt.message_id.clone(), receipt)
                        .is_some()
                {
                    return Err(Error::Snapshot);
                }
            }
            ledger.portfolios.insert(
                p.id,
                Portfolio {
                    allowance: p.allowance,
                    receipts,
                },
            );
        }
        ledger.advance(now)?;
        Ok(ledger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledger() -> Ledger {
        let mut ledger = Ledger::default();
        ledger.configure("business", Allowance::Default250).unwrap();
        ledger
    }
    fn event<'a>(message_id: &'a str, recipient: &'a str, at: u64) -> Observation<'a> {
        Observation {
            portfolio: "business",
            message_id,
            recipient,
            status: MessageStatus::Delivered,
            delivered_at: at,
            outside_service_window: true,
        }
    }
    #[test]
    fn unique_recipients_roll_at_exact_boundary_and_repeat_delivery_extends_usage() {
        let mut ledger = ledger();
        ledger.observe(event("a", "15551234567", 100), 100).unwrap();
        ledger.observe(event("b", "15551234567", 200), 200).unwrap();
        assert_eq!(ledger.usage("business", 100 + WINDOW_SECONDS).unwrap(), 1);
        assert_eq!(ledger.usage("business", 200 + WINDOW_SECONDS).unwrap(), 0);
        assert_eq!(ledger.usage("business", 199), Err(Error::Clock));
    }
    #[test]
    fn non_delivery_transitions_and_service_windows_do_not_extend_usage() {
        let mut ledger = ledger();
        for status in [
            MessageStatus::Accepted,
            MessageStatus::Sent,
            MessageStatus::Read,
            MessageStatus::Played,
            MessageStatus::Failed,
        ] {
            let mut observation = event("ignored", "15551234567", 100);
            observation.status = status;
            assert!(!ledger.observe(observation, 100).unwrap());
        }
        ledger.observe(event("a", "15551234567", 100), 100).unwrap();
        let mut exempt = event("b", "15551234567", 200);
        exempt.outside_service_window = false;
        ledger.observe(exempt, 200).unwrap();
        assert_eq!(ledger.usage("business", 100 + WINDOW_SECONDS).unwrap(), 0);
        assert_eq!(
            ledger
                .admission("business", "15551234567", false, 100 + WINDOW_SECONDS)
                .unwrap(),
            Admission::Exempt
        );
    }
    #[test]
    fn shared_portfolio_deduplicates_and_other_portfolios_are_isolated() {
        let mut ledger = ledger();
        ledger.configure("other", Allowance::Unlimited).unwrap();
        ledger
            .observe(event("phone-one-message", "15551234567", 100), 100)
            .unwrap();
        ledger
            .observe(event("phone-two-message", "15551234567", 100), 100)
            .unwrap();
        assert_eq!(ledger.usage("business", 100).unwrap(), 1);
        assert_eq!(ledger.usage("other", 100).unwrap(), 0);
        assert_eq!(
            ledger
                .admission("business", "15551234567", true, 100)
                .unwrap(),
            Admission::ExistingRecipient
        );
        assert_eq!(
            ledger.admission("other", "15551234567", true, 100).unwrap(),
            Admission::Available
        );
    }
    #[test]
    fn receipts_are_idempotent_and_restore_does_not_double_count() {
        let mut ledger = ledger();
        let receipt = event("a", "15551234567", 100);
        assert!(ledger.observe(receipt, 100).unwrap());
        assert!(!ledger.observe(receipt, 101).unwrap());
        assert_eq!(
            ledger.observe(event("a", "15551234568", 100), 101),
            Err(Error::Conflict)
        );
        let snapshot =
            serde_json::from_value(serde_json::to_value(ledger.snapshot()).unwrap()).unwrap();
        let mut restored = Ledger::restore(snapshot, 101).unwrap();
        assert!(!restored.observe(receipt, 101).unwrap());
        assert_eq!(restored.usage("business", 101).unwrap(), 1);
        restored.remove("business");
        assert_eq!(
            restored.usage("business", 101),
            Err(Error::UnknownPortfolio)
        );
        restored.clear();
        assert!(restored.snapshot().portfolios.is_empty());
    }
    #[test]
    fn allowance_is_a_preview_and_actual_delivery_truth_is_retained() {
        let mut ledger = ledger();
        for i in 0..250 {
            ledger
                .observe(
                    event(&format!("message-{i}"), &format!("1555{i:07}"), 100),
                    100,
                )
                .unwrap();
        }
        assert_eq!(
            ledger
                .admission("business", "19999999999", true, 100)
                .unwrap(),
            Admission::Exhausted
        );
        ledger
            .observe(event("over", "19999999999", 100), 100)
            .unwrap();
        assert_eq!(ledger.usage("business", 100).unwrap(), 251);
        ledger
            .configure("business", Allowance::TwoThousand)
            .unwrap();
        assert_eq!(
            ledger
                .admission("business", "18888888888", true, 100)
                .unwrap(),
            Admission::Available
        );
        assert_eq!(ledger.usage("business", 100).unwrap(), 251);
    }
    #[test]
    fn snapshot_rejects_duplicate_and_future_receipts_and_foreign_identity_shapes() {
        let mut ledger = ledger();
        ledger.observe(event("a", "15551234567", 100), 100).unwrap();
        let original = ledger.snapshot();
        let mut duplicate = original.clone();
        duplicate.portfolios.push(duplicate.portfolios[0].clone());
        assert_eq!(
            Ledger::restore(duplicate, 100).unwrap_err(),
            Error::Snapshot
        );
        let mut duplicate = original.clone();
        let receipt = duplicate.portfolios[0].receipts[0].clone();
        duplicate.portfolios[0].receipts.push(receipt);
        assert_eq!(
            Ledger::restore(duplicate, 100).unwrap_err(),
            Error::Snapshot
        );
        let mut future = original;
        future.portfolios[0].receipts[0].delivered_at = 101;
        assert_eq!(Ledger::restore(future, 101).unwrap_err(), Error::Snapshot);
        assert_eq!(
            ledger.observe(event("b", "US.ENT.parent", 100), 100),
            Err(Error::Identifier)
        );
    }
    #[test]
    fn local_storage_limits_are_independent_of_native_allowance() {
        let mut ledger = Ledger::default();
        for i in 0..MAX_PORTFOLIOS {
            ledger
                .configure(&format!("business-{i}"), Allowance::Unlimited)
                .unwrap();
        }
        assert_eq!(
            ledger.configure("overflow", Allowance::Unlimited),
            Err(Error::Capacity)
        );
        let mut snapshot = ledger.snapshot();
        snapshot.portfolios[0].receipts = vec![
            Receipt {
                message_id: "a".into(),
                recipient: "15551234567".into(),
                delivered_at: 0,
                outside_service_window: true
            };
            MAX_RECEIPTS + 1
        ];
        assert_eq!(Ledger::restore(snapshot, 0).unwrap_err(), Error::Capacity);
    }
}
