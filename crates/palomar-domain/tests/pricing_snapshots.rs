//! Accounting JSON is independent of the unresolved webhook placement contract.
use palomar_domain::pricing::{Allowance, Billing, Context, Month, Policy, Receipt, Treatment};
use serde_json::{Value, json};

fn context(year: u16, month: u8) -> Context {
    Context {
        month: Month::new(year, month).unwrap(),
        billing: Billing::Available,
        policy: Policy::Standard,
    }
}

fn restore<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(value).unwrap()).unwrap()
}

#[test]
fn exhausted_allowance_and_receipt_survive_json_without_a_second_delivery_charge() {
    let context = context(2026, 12);
    // Independent persisted boundary: restoring 999 must leave exactly one free delivery.
    let mut allowance: Allowance = serde_json::from_value(json!({
        "month": {"year": 2026, "month": 12}, "used": 999
    }))
    .unwrap();
    let mut free = Receipt::default();
    assert_eq!(
        free.settle(&mut allowance, context),
        Ok(Treatment::FreeTier)
    );
    let mut allowance: Allowance = restore(&allowance);
    let mut free: Receipt = restore(&free);
    assert_eq!(allowance.used(), 1000);
    assert_eq!(
        free.settle(&mut allowance, context),
        Ok(Treatment::FreeTier)
    );
    let mut paid = Receipt::default();
    assert_eq!(
        paid.settle(&mut allowance, context),
        Ok(Treatment::Billable)
    );
    assert_eq!(
        serde_json::to_value(&paid).unwrap(),
        json!({
            "state": "settled", "month": {"year": 2026, "month": 12}, "treatment": "billable"
        })
    );
    let mut paid: Receipt = restore(&paid);
    assert_eq!(
        paid.settle(&mut allowance, context),
        Ok(Treatment::Billable)
    );
    assert_eq!(allowance.used(), 1000);
}

#[test]
fn restored_prior_month_receipts_do_not_consume_the_new_month_allowance() {
    let december = context(2026, 12);
    let january = context(2027, 1);
    let mut allowance = Allowance::new(december.month);
    let mut prior = Receipt::default();
    prior.settle(&mut allowance, december).unwrap();
    let mut prior: Receipt = restore(&prior);
    let mut allowance: Allowance = restore(&allowance);
    assert_eq!(
        Receipt::default().settle(&mut allowance, january),
        Ok(Treatment::FreeTier)
    );
    assert_eq!(
        prior.settle(&mut allowance, january),
        Ok(Treatment::FreeTier)
    );
    assert_eq!(allowance.used(), 1);
}

#[test]
fn legacy_and_pending_receipts_round_trip_without_inventing_an_allowance() {
    let september = context(2026, 9);
    let mut allowance = Allowance::new(september.month);
    let mut receipt: Receipt = serde_json::from_value(json!({"state":"pending"})).unwrap();
    assert_eq!(
        serde_json::to_value(&receipt).unwrap(),
        json!({"state":"pending"})
    );
    assert_eq!(
        receipt.settle(&mut allowance, september),
        Ok(Treatment::LegacyFree)
    );
    assert_eq!(restore(&receipt), receipt);
    assert_eq!(restore(&allowance), allowance);
    assert_eq!(allowance.used(), 0);
    assert!(serde_json::from_value::<Receipt>(json!({})).is_err());
    assert!(serde_json::from_value::<Allowance>(Value::Null).is_err());
}

#[test]
fn corrupt_snapshots_cannot_reset_or_expand_the_free_allowance() {
    for invalid in [
        json!({"month":{"year":2026,"month":12},"used":1001}),
        json!({"month":{"year":2026,"month":12},"used":-1}),
        json!({"month":{"year":2026,"month":12},"used":1.5}),
        json!({"month":{"year":2026,"month":13},"used":0}),
        json!({"month":{"year":2026,"month":9},"used":1}),
        json!({"month":{"year":2026,"month":12}}),
        json!({"month":{"year":2026,"month":12},"used":0,"reset":true}),
    ] {
        assert!(
            serde_json::from_value::<Allowance>(invalid.clone()).is_err(),
            "{invalid}"
        );
    }
    for invalid in [
        json!({"state":"pending","treatment":"billable"}),
        json!({"state":"settled","month":{"year":2026,"month":12}}),
        json!({"state":"settled","month":{"year":2026,"month":9},"treatment":"free_tier"}),
        json!({"state":"settled","month":{"year":2026,"month":12},"treatment":"legacy_free"}),
        json!({"state":"settled","month":{"year":2026,"month":12},"treatment":"unknown"}),
        json!({"state":"settled","month":{"year":2026,"month":12},"treatment":"free_tier","reset":true}),
    ] {
        assert!(
            serde_json::from_value::<Receipt>(invalid.clone()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn unsuccessful_settlement_stays_pending_across_restart() {
    let mut context = context(2026, 12);
    let mut allowance: Allowance = serde_json::from_value(json!({
        "month":{"year":2026,"month":12}, "used":1000
    }))
    .unwrap();
    let mut receipt = Receipt::default();
    context.billing = Billing::Unknown;
    assert!(receipt.settle(&mut allowance, context).is_err());
    let mut receipt: Receipt = restore(&receipt);
    assert_eq!(receipt, Receipt::default());
    context.billing = Billing::Available;
    assert_eq!(
        receipt.settle(&mut allowance, context),
        Ok(Treatment::Billable)
    );
}
