//! `allowance::sync` during `cancel` for a subscriber with many subscriptions.

extern crate std;

use super::setup::{expect_err, Setup, AMOUNT, CAP};
use crate::{Error, MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN};

#[test]
fn cancel_with_fifty_subscriptions_syncs_the_allowance() {
    let s = Setup::new();
    let ids: std::vec::Vec<u64> = (0..50).map(|_| s.subscribe()).collect();
    assert_eq!(s.allowance(), 50 * CAP);

    s.client.cancel(&s.subscriber, &ids[0]);

    // sync ran to completion: the allowance equals the cap still chargeable
    // across the 49 remaining subscriptions.
    assert_eq!(s.allowance(), 49 * CAP);
}

#[test]
fn subscribe_at_cap_fails_and_cancel_still_syncs() {
    let s = Setup::new();
    // Fill the per-token open-subscription cap exactly.
    let ids: std::vec::Vec<u64> = (0..MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN)
        .map(|_| s.subscribe())
        .collect();
    assert_eq!(
        s.allowance(),
        MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN as i128 * CAP
    );

    // One more subscription for the same subscriber and token is rejected.
    expect_err(
        s.client.try_subscribe(
            &s.subscriber,
            &s.merchant,
            &s.token.address,
            &AMOUNT,
            &1_000,
            &CAP,
            &0,
            &0,
        ),
        Error::TooManySubscriptions,
    );

    // Cancel still works at the cap and `allowance::sync` completes.
    s.client.cancel(&s.subscriber, &ids[0]);
    assert_eq!(
        s.allowance(),
        (MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN as i128 - 1) * CAP
    );
}
