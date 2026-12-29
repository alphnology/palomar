//! Standard service-message allowance rules; no account, clock or wire adapter.
//!
//! The caller supplies the calendar month in the owning account's timezone and
//! confirms standard service policy. Exemption/FEP eligibility, monetary rates,
//! and status-object placement are deliberately not inferred. Calendar resolution
//! is explicit through the documented account timezone mapping in `calendar`.
//! Keep one allowance per phone and one receipt per accepted service message.

pub mod calendar;
use serde::{Deserialize, Serialize};

/// Documented monthly free allowance from October 2026.
pub const FREE_SERVICE_MESSAGES: u16 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "MonthSnapshot", into = "MonthSnapshot")]
pub struct Month {
    year: u16,
    month: u8,
}
impl Month {
    /// Construct a Gregorian calendar month, independently of any UTC offset.
    /// # Errors
    /// Rejects invalid month numbers and years outside 1..=9999.
    pub fn new(year: u16, month: u8) -> Result<Self, Error> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err(Error::InvalidMonth);
        }
        Ok(Self { year, month })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MonthSnapshot {
    year: u16,
    month: u8,
}
impl TryFrom<MonthSnapshot> for Month {
    type Error = Error;
    fn try_from(value: MonthSnapshot) -> Result<Self, Error> {
        Self::new(value.year, value.month)
    }
}
impl From<Month> for MonthSnapshot {
    fn from(value: Month) -> Self {
        Self {
            year: value.year,
            month: value.month,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Billing {
    Available,
    MissingPaymentMethod,
    Unknown,
}

/// Only the documented standard service policy is settled here. Other policy
/// inputs remain explicit until their accounting and precedence are established.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Standard,
    Exempt,
    FreeEntryPoint,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub month: Month,
    pub billing: Billing,
    pub policy: Policy,
}

/// Internal classification, not a Graph pricing object or amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Treatment {
    LegacyFree,
    FreeTier,
    Billable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Account timezone is absent or unknown.")]
    UnknownTimezone,
    #[error("Invalid calendar month.")]
    InvalidMonth,
    #[error("A previous accounting month cannot replace the current allowance.")]
    EarlierMonth,
    #[error("This policy requires separately verified accounting rules.")]
    UnsupportedPolicy,
    #[error("Billing eligibility is unknown after the allowance is exhausted.")]
    UnknownBilling,
    #[error("The allowance is exhausted and a payment method is required.")]
    PaymentRequired,
    #[error("Invalid service-pricing accounting snapshot.")]
    InvalidSnapshot,
}

/// Constant-size accounting for one phone. The count saturates at the free
/// allowance: a monetary or all-delivery counter is a different responsibility.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AllowanceSnapshot", into = "AllowanceSnapshot")]
pub struct Allowance {
    month: Month,
    used: u16,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowanceSnapshot {
    month: Month,
    used: u16,
}

impl TryFrom<AllowanceSnapshot> for Allowance {
    type Error = Error;

    fn try_from(value: AllowanceSnapshot) -> Result<Self, Error> {
        if value.used > FREE_SERVICE_MESSAGES || (legacy(value.month) && value.used != 0) {
            return Err(Error::InvalidSnapshot);
        }
        Ok(Self {
            month: value.month,
            used: value.used,
        })
    }
}

impl From<Allowance> for AllowanceSnapshot {
    fn from(value: Allowance) -> Self {
        Self {
            month: value.month,
            used: value.used,
        }
    }
}

fn legacy(month: Month) -> bool {
    month
        < (Month {
            year: 2026,
            month: 10,
        })
}
impl Allowance {
    #[must_use]
    pub const fn new(month: Month) -> Self {
        Self { month, used: 0 }
    }

    #[must_use]
    pub const fn used(&self) -> u16 {
        self.used
    }

    /// Preview without counting accepted, sent, failed or replayed messages.
    /// # Errors
    /// Rejects regressed periods, unresolved policies/billing or missing payment.
    pub fn quote(&self, context: Context) -> Result<Treatment, Error> {
        if context.month < self.month {
            return Err(Error::EarlierMonth);
        }
        if context.policy != Policy::Standard {
            return Err(Error::UnsupportedPolicy);
        }
        if legacy(context.month) {
            return Ok(Treatment::LegacyFree);
        }
        let used = if context.month == self.month {
            self.used
        } else {
            0
        };
        if used < FREE_SERVICE_MESSAGES {
            return Ok(Treatment::FreeTier);
        }
        match context.billing {
            Billing::Available => Ok(Treatment::Billable),
            Billing::MissingPaymentMethod => Err(Error::PaymentRequired),
            Billing::Unknown => Err(Error::UnknownBilling),
        }
    }
}

/// Per-message settlement guard. Adapters must retain this with the message and
/// validate its phone ownership before using the allowance. It is not a WAL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ReceiptSnapshot", into = "ReceiptSnapshot")]
pub struct Receipt {
    settlement: Option<(Month, Treatment)>,
}

// An explicit pending state distinguishes a genuinely unsettled message from an
// omitted or truncated record. No default settlement or allowance is inferred.
#[derive(Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum ReceiptSnapshot {
    Pending {},
    Settled { month: Month, treatment: Treatment },
}

impl TryFrom<ReceiptSnapshot> for Receipt {
    type Error = Error;

    fn try_from(value: ReceiptSnapshot) -> Result<Self, Error> {
        match value {
            ReceiptSnapshot::Pending {} => Ok(Self::default()),
            ReceiptSnapshot::Settled { month, treatment } => {
                if legacy(month) != (treatment == Treatment::LegacyFree) {
                    return Err(Error::InvalidSnapshot);
                }
                Ok(Self {
                    settlement: Some((month, treatment)),
                })
            }
        }
    }
}

impl From<Receipt> for ReceiptSnapshot {
    fn from(value: Receipt) -> Self {
        match value.settlement {
            None => Self::Pending {},
            Some((month, treatment)) => Self::Settled { month, treatment },
        }
    }
}

impl Receipt {
    /// Settle only an actual delivery, atomically with the owning message's
    /// transition. Subsequent reads/replays return the frozen classification.
    /// # Errors
    /// Returns a quote error without changing either receipt or allowance.
    pub fn settle(
        &mut self,
        allowance: &mut Allowance,
        context: Context,
    ) -> Result<Treatment, Error> {
        if let Some((_, treatment)) = self.settlement {
            return Ok(treatment);
        }
        let treatment = allowance.quote(context)?;
        if allowance.month != context.month {
            allowance.month = context.month;
            allowance.used = 0;
        }
        if treatment == Treatment::FreeTier {
            allowance.used += 1;
        }
        self.settlement = Some((context.month, treatment));
        Ok(treatment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(year: u16, month: u8) -> Context {
        Context {
            month: Month::new(year, month).unwrap(),
            billing: Billing::Available,
            policy: Policy::Standard,
        }
    }

    #[test]
    fn allowance_counts_delivery_once_and_stops_at_the_documented_boundary() {
        let context = context(2026, 10);
        let mut allowance = Allowance::new(context.month);
        for _ in 0..FREE_SERVICE_MESSAGES {
            let mut receipt = Receipt::default();
            assert_eq!(allowance.quote(context), Ok(Treatment::FreeTier));
            assert_eq!(
                receipt.settle(&mut allowance, context),
                Ok(Treatment::FreeTier)
            );
            assert_eq!(
                receipt.settle(&mut allowance, context),
                Ok(Treatment::FreeTier)
            );
        }
        assert_eq!(allowance.used(), FREE_SERVICE_MESSAGES);
        for _ in 0..100 {
            assert_eq!(
                Receipt::default().settle(&mut allowance, context),
                Ok(Treatment::Billable)
            );
        }
        assert_eq!(allowance.used(), FREE_SERVICE_MESSAGES);
    }

    #[test]
    fn preview_does_not_count_and_policy_cutover_uses_the_supplied_local_month() {
        let september = context(2026, 9);
        let mut allowance = Allowance::new(september.month);
        assert_eq!(allowance.quote(september), Ok(Treatment::LegacyFree));
        assert_eq!(
            Receipt::default().settle(&mut allowance, september),
            Ok(Treatment::LegacyFree)
        );
        assert_eq!(allowance.used(), 0);
        let october = context(2026, 10);
        for _ in 0..2000 {
            assert_eq!(allowance.quote(october), Ok(Treatment::FreeTier));
        }
        assert_eq!(allowance.used(), 0);
    }

    #[test]
    fn exhausted_unknown_or_unfunded_accounts_fail_without_consuming_a_receipt() {
        let mut context = context(2026, 12);
        let mut allowance = Allowance {
            month: context.month,
            used: FREE_SERVICE_MESSAGES,
        };
        let before = allowance.clone();
        let mut receipt = Receipt::default();
        context.billing = Billing::Unknown;
        assert_eq!(
            receipt.settle(&mut allowance, context),
            Err(Error::UnknownBilling)
        );
        context.billing = Billing::MissingPaymentMethod;
        assert_eq!(
            receipt.settle(&mut allowance, context),
            Err(Error::PaymentRequired)
        );
        assert_eq!(receipt, Receipt::default());
        assert_eq!(allowance, before);
        context.billing = Billing::Available;
        assert_eq!(
            receipt.settle(&mut allowance, context),
            Ok(Treatment::Billable)
        );
    }

    #[test]
    fn month_rollover_does_not_recount_old_receipts_or_accept_clock_regression() {
        let december = context(2026, 12);
        let mut allowance = Allowance::new(december.month);
        let mut old = Receipt::default();
        old.settle(&mut allowance, december).unwrap();
        let january = context(2027, 1);
        Receipt::default().settle(&mut allowance, january).unwrap();
        assert_eq!(allowance.used(), 1);
        assert_eq!(
            old.settle(&mut allowance, december),
            Ok(Treatment::FreeTier)
        );
        assert_eq!(allowance.used(), 1);
        let before = allowance.clone();
        assert_eq!(
            Receipt::default().settle(&mut allowance, december),
            Err(Error::EarlierMonth)
        );
        assert_eq!(allowance, before);
    }

    #[test]
    fn phones_are_independent_and_unknown_policy_is_never_guessed() {
        let mut context = context(2026, 10);
        let mut first = Allowance {
            month: context.month,
            used: FREE_SERVICE_MESSAGES,
        };
        let second = Allowance::new(context.month);
        assert_eq!(first.quote(context), Ok(Treatment::Billable));
        assert_eq!(second.quote(context), Ok(Treatment::FreeTier));
        for policy in [Policy::Unknown, Policy::Exempt, Policy::FreeEntryPoint] {
            context.policy = policy;
            assert_eq!(
                Receipt::default().settle(&mut first, context),
                Err(Error::UnsupportedPolicy)
            );
        }
        assert_eq!(first.used(), FREE_SERVICE_MESSAGES);
        for (year, month) in [(0, 1), (10000, 1), (2026, 0), (2026, 13)] {
            assert_eq!(Month::new(year, month), Err(Error::InvalidMonth));
        }
    }
}
