//! subscribe_until: an end ledger after which a subscription can never be
//! charged. It only narrows what the merchant may do.

use super::setup::{expect_err, Setup, AMOUNT, CAP, INTERVAL, START_LEDGER};
use crate::Error;

fn subscribe_until(s: &Setup, expires_at: u32) -> u64 {
    s.client.subscribe_until(
        &s.subscriber,
        &s.merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &expires_at,
    )
}

#[test]
fn charges_work_up_to_and_including_the_end_ledger() {
    let s = Setup::new();
    let end = START_LEDGER + 2 * INTERVAL;
    let id = subscribe_until(&s, end);
    // The end ledger is persisted on the subscription.
    assert_eq!(s.sub(id).expires_at, end);

    s.client.charge(&s.merchant, &id);
    s.advance(INTERVAL);
    s.client.charge(&s.merchant, &id);
    // Exactly at the end ledger a charge is still allowed.
    s.advance(INTERVAL);
    assert_eq!(s.ledger(), end);
    assert!(s.client.is_chargeable(&id));
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).total_charged, 3 * AMOUNT);
}

#[test]
fn no_charge_is_allowed_after_the_end_ledger() {
    let s = Setup::new();
    let end = START_LEDGER + INTERVAL;
    let id = subscribe_until(&s, end);
    assert_eq!(s.sub(id).expires_at, end);

    s.set_ledger(end + 1);
    assert!(!s.client.is_chargeable(&id));
    let before = s.snapshot(id);
    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::SubscriptionExpired,
    );
    // A refused charge must not mutate any subscription state.
    assert_eq!(s.snapshot(id), before);
    assert_eq!(s.sub(id).expires_at, end);
}

#[test]
fn an_end_ledger_that_is_not_in_the_future_is_refused() {
    let s = Setup::new();
    let current = s.ledger();
    assert_eq!(current, START_LEDGER);

    // (expires_at, should_succeed)
    let cases = [
        (0u32, true),
        (current - 1, false),
        (current, false),
        (current + 1, true),
    ];

    for (expires_at, should_succeed) in cases {
        let next_id_before = s.client.get_subscription_count();
        if should_succeed {
            let id = subscribe_until(&s, expires_at);
            assert_eq!(id, next_id_before + 1);
            assert_eq!(s.sub(id).expires_at, expires_at);
            assert_eq!(s.client.get_subscription_count(), next_id_before + 1);
        } else {
            expect_err(
                s.client.try_subscribe_until(
                    &s.subscriber,
                    &s.merchant,
                    &s.token.address,
                    &AMOUNT,
                    &INTERVAL,
                    &CAP,
                    &0,
                    &expires_at,
                ),
                Error::InvalidExpiry,
            );
            // A rejected call must not consume a subscription id.
            assert_eq!(s.client.get_subscription_count(), next_id_before);
        }
    }
}

#[test]
fn a_plain_subscription_has_no_end() {
    let s = Setup::new();
    let id = s.subscribe();
    // A plain subscription is unbounded: expires_at == 0 means "never".
    assert_eq!(s.sub(id).expires_at, 0);

    s.set_ledger(START_LEDGER + 50_000);
    assert!(s.client.is_chargeable(&id));
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).expires_at, 0);
}

#[test]
fn a_trial_subscription_has_no_end_and_stays_chargeable_after_its_trial() {
    // `subscribe_until` takes no trial: trials and expiry are granted by the
    // two entry points separately. A plain trial subscription therefore has
    // no end ledger, and its first charge becomes available exactly when the
    // trial is over.
    let s = Setup::new();
    let trial = 2 * INTERVAL;
    let id = s.client.subscribe(
        &s.subscriber,
        &s.merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &trial,
    );
    assert_eq!(s.sub(id).trial_ledgers, trial);
    assert_eq!(s.sub(id).expires_at, 0);

    s.advance(INTERVAL);
    assert!(!s.client.is_chargeable(&id));
    s.advance(INTERVAL);
    assert!(s.client.is_chargeable(&id));
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).total_charged, AMOUNT);
}

#[test]
fn is_chargeable_is_false_past_expiry_even_when_active_and_elapsed() {
    let s = Setup::new();
    let end = START_LEDGER + INTERVAL;
    let id = subscribe_until(&s, end);

    // Status is Active and the interval has elapsed, but we are past expiry.
    s.set_ledger(end + 1);
    assert!(!s.client.is_chargeable(&id));
}

#[test]
fn is_chargeable_is_true_at_exactly_expiry() {
    let s = Setup::new();
    let end = START_LEDGER + INTERVAL;
    let id = subscribe_until(&s, end);

    s.set_ledger(end);
    assert!(s.client.is_chargeable(&id));
}
