//! subscribe_until: an end ledger after which a subscription can never be
//! charged. It only narrows what the merchant may do.

use super::setup::{expect_err, Setup, AMOUNT, CAP, INTERVAL, START_LEDGER};
use crate::{Error, SubStatus};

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

fn subscribe_until_with_trial(s: &Setup, trial_ledgers: u32, expires_at: u32) -> u64 {
    s.client.subscribe_until(
        &s.subscriber,
        &s.merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &trial_ledgers,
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
            assert_eq!(id, next_id_before);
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
fn a_trial_that_ends_after_expiry_makes_the_first_charge_impossible() {
    let s = Setup::new();
    let end = START_LEDGER + INTERVAL;
    // The trial runs well past the subscription's expiry.
    let id = subscribe_until_with_trial(&s, 10 * INTERVAL, end);
    assert_eq!(s.sub(id).expires_at, end);
    assert_eq!(s.sub(id).trial_ledgers, 10 * INTERVAL);

    // While the trial is still running the subscription is not chargeable.
    s.advance(INTERVAL);
    assert_eq!(s.ledger(), end);
    assert!(!s.client.is_chargeable(&id));

    // Once the trial would end, the subscription has already expired.
    s.set_ledger(end + 1);
    assert!(!s.client.is_chargeable(&id));
    let before = s.snapshot(id);
    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::SubscriptionExpired,
    );
    assert_eq!(s.snapshot(id), before);
}

#[test]
fn a_trial_that_ends_before_expiry_allows_a_first_charge() {
    let s = Setup::new();
    let end = START_LEDGER + 10 * INTERVAL;
    let trial = 2 * INTERVAL;
    let id = subscribe_until_with_trial(&s, trial, end);
    assert_eq!(s.sub(id).expires_at, end);
    assert_eq!(s.sub(id).trial_ledgers, trial);

    // During the trial nothing can be charged.
    s.advance(INTERVAL);
    assert!(!s.client.is_chargeable(&id));

    // After the trial ends the first charge succeeds.
    s.advance(INTERVAL);
    assert_eq!(s.ledger(), START_LEDGER + trial);
    assert!(s.client.is_chargeable(&id));
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).total_charged, AMOUNT);

    // A charge after expiry fails.
    s.set_ledger(end + 1);
    assert!(!s.client.is_chargeable(&id));
    let before = s.snapshot(id);
    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::SubscriptionExpired,
    );
    assert_eq!(s.snapshot(id), before);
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

#[test]
fn resuming_an_expired_subscription_succeeds_but_charge_still_fails() {
    // Current behaviour (see #385 and docs/design/385-386-expiry-resume-and-allowance.md):
    // `resume` only inspects `status`, not `expires_at`, so a paused
    // subscription that has passed its end ledger can still transition back to
    // `Active`. Charging remains blocked by `charge`'s expiry check.
    let s = Setup::new();
    let end = START_LEDGER + INTERVAL;
    let id = subscribe_until(&s, end);

    s.client.pause(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Paused);

    // Move strictly past expiry while the subscription is paused.
    s.set_ledger(end + 1);
    s.client.resume(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Active);
    assert_eq!(s.sub(id).next_charge_ledger, end + 1);
    assert_eq!(s.sub(id).expires_at, end);

    // Even though it is Active again, it is not chargeable and charge refuses.
    assert!(!s.client.is_chargeable(&id));
    let before = s.snapshot(id);
    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::SubscriptionExpired,
    );
    assert_eq!(s.snapshot(id), before);
// Issue #382 ----------------------------------------------------------------

/// At exactly `expires_at`: `charge` succeeds, `is_chargeable` is true, and
/// `charge_status` is `Chargeable`. One ledger later: `charge` is refused
/// with `SubscriptionExpired`, `is_chargeable` is false, `charge_status` is
/// `Expired`, and no subscription state was changed by the refused call.
#[test]
fn charge_at_exactly_expires_at_succeeds_and_one_ledger_after_is_refused() {
    use crate::ChargeStatus;

    let s = Setup::new();
    // expires_at is exactly one interval ahead so the first charge falls due
    // right at the boundary.
    let expires_at = START_LEDGER + INTERVAL;
    let id = subscribe_until(&s, expires_at);

    // --- at exactly expires_at ---
    s.set_ledger(expires_at);
    assert_eq!(s.ledger(), expires_at);

    // is_chargeable and charge_status must both agree the subscription is due.
    assert!(s.client.is_chargeable(&id), "is_chargeable should be true at expires_at");
    assert_eq!(
        s.client.charge_status(&id),
        ChargeStatus::Chargeable,
        "charge_status should be Chargeable at expires_at"
    );

    // charge must succeed at this ledger.
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).total_charged, AMOUNT);

    // --- one ledger past expires_at ---
    // We need a fresh subscription to test the refused side cleanly.
    // Advance back to a point where subscribe_until can create one strictly
    // in the future, then jump to expires_at + 1 to test the refusal.
    let expires_at2 = s.ledger() + INTERVAL; // next boundary
    s.set_ledger(expires_at2 - INTERVAL);    // back to subscription start
    let id2 = subscribe_until(&s, expires_at2);

    s.set_ledger(expires_at2 + 1);

    // is_chargeable and charge_status must both report the subscription expired.
    assert!(!s.client.is_chargeable(&id2), "is_chargeable should be false one ledger past expires_at");
    assert_eq!(
        s.client.charge_status(&id2),
        ChargeStatus::Expired,
        "charge_status should be Expired one ledger past expires_at"
    );

    // Capture a full snapshot: subscription record, balances and allowance.
    let before = s.snapshot(id2);

    // charge must be refused.
    expect_err(
        s.client.try_charge(&s.merchant, &id2),
        crate::Error::SubscriptionExpired,
    );

    // The refused charge must not have mutated any state.
    assert_eq!(
        s.snapshot(id2),
        before,
        "a refused charge must not change any subscription state"
    );
}
