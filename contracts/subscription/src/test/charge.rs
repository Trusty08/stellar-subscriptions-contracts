//! Tests for the `charge` entrypoint.
//!
//! Covers wallet-address merchants as well as contract-account merchants
//! (C... addresses) to confirm authorization semantics are identical.

extern crate std;

use soroban_sdk::{testutils::Address as _, Address};

use super::setup::{expect_err, Setup, AMOUNT, INTERVAL};
use crate::{Error, SubStatus};

#[test]
fn charge_by_contract_merchant_succeeds() {
    let s = Setup::new();
    let merchant_contract = s.env.register(super::setup::MerchantContract, ());
    let merchant_client =
        super::setup::MerchantContractClient::new(&s.env, &merchant_contract);
    let id = s.subscribe_with_merchant(&merchant_contract);

    merchant_client.charge(&s.client.address, &id);

    assert_eq!(s.sub(id).total_charged, AMOUNT);
    assert_eq!(s.sub(id).status, SubStatus::Active);
    assert_eq!(s.balance(&merchant_contract), AMOUNT);
}

#[test]
fn charge_by_a_third_party_for_a_contract_merchant_fails() {
    let s = Setup::new();
    let merchant_contract = s.env.register(super::setup::MerchantContract, ());
    let id = s.subscribe_with_merchant(&merchant_contract);

    let stranger = Address::generate(&s.env);
    expect_err(
        s.client.try_charge(&stranger, &id),
        Error::NotMerchant,
    );
    assert_eq!(s.sub(id).total_charged, 0);
    assert_eq!(s.balance(&merchant_contract), 0);
}

#[test]
fn charge_moves_funds_and_advances_the_schedule() {
    let s = Setup::new();
    let id = s.subscribe();
    let before = s.snapshot(id);

    s.client.charge(&s.merchant, &id);

    let after = s.snapshot(id);
    assert_eq!(after.sub.total_charged, before.sub.total_charged + AMOUNT);
    assert_eq!(after.sub.last_charge_ledger, s.ledger());
    assert_eq!(
        after.sub.next_charge_ledger,
        before.sub.next_charge_ledger + INTERVAL
    );
    assert_eq!(after.subscriber_balance, before.subscriber_balance - AMOUNT);
    assert_eq!(after.merchant_balance, before.merchant_balance + AMOUNT);
    // The token's allowance is consumed by the `transfer_from`, so it drops
    // by exactly one period as well.
    assert_eq!(after.allowance, before.allowance - AMOUNT);
}

#[test]
fn a_second_charge_before_the_interval_elapses_is_refused() {
    let s = Setup::new();
    let id = s.subscribe();
    s.client.charge(&s.merchant, &id);
    let before = s.snapshot(id);

    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::IntervalNotElapsed,
    );
    assert_eq!(s.snapshot(id), before);

    s.advance(INTERVAL);
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).total_charged, 2 * AMOUNT);
}

#[test]
fn a_charge_that_would_exceed_the_cap_is_refused() {
    let s = Setup::new();
    // Exactly one period fits under the cap.
    let id = s.subscribe_with(AMOUNT, INTERVAL, AMOUNT);
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::Exhausted);

    s.advance(INTERVAL);
    let before = s.snapshot(id);
    expect_err(s.client.try_charge(&s.merchant, &id), Error::CapExceeded);
    assert_eq!(s.snapshot(id), before);
    assert_eq!(s.sub(id).total_charged, AMOUNT);
}
