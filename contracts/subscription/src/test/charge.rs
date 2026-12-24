//!
//! Covers wallet-address merchants as well as contract-account merchants
//! (C... addresses) to confirm authorization semantics are identical, and
//! the charge-time transition to Exhausted that clears the plan index.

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
use plan::{PlanContract, PlanContractClient};
use soroban_sdk::{
    contract, contractimpl, testutils::Address as _, Address, Env,
};

use super::setup::{expect_err, Setup, AMOUNT, CAP, INTERVAL};
use crate::{Error, SubStatus, SubscriptionContract, SubscriptionContractClient};

/// Minimal merchant contract. Its contract address is the merchant, so the
/// subscription contract will call `merchant.require_auth()` on a C...
/// address. `charge` is forwarded through it so the subscription contract
/// sees the merchant contract as the caller.
#[contract]
pub struct MerchantContract;

#[contractimpl]
impl MerchantContract {
    /// Have the merchant contract itself invoke `charge` on the subscription
    /// contract.
    pub fn charge(
        env: Env,
        subscription: Address,
        subscription_id: u64,
    ) -> Result<(), crate::Error> {
        let client = SubscriptionContractClient::new(&env, &subscription);
        client.charge(&env.current_contract_address(), &subscription_id)
    }
}

#[test]
fn charge_by_contract_merchant_succeeds() {
    let s = Setup::new();

    // Deploy a contract-address merchant and subscribe to it.
    let merchant_contract = s.env.register(MerchantContract, ());
    let id = s.client.subscribe(
        &s.subscriber,
        &merchant_contract,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &0,
    );

    // The merchant contract invokes `charge` on its own behalf.
    MerchantContractClient::new(&s.env, &merchant_contract)
        .charge(&s.client.address, &id);

    let sub = s.client.get_subscription_by_id(&id);
    assert_eq!(sub.total_charged, AMOUNT);
    testutils::{Address as _, Register as _},
    Address, String,
};

use super::setup::{expect_err, Setup, AMOUNT, CAP, INTERVAL};
use crate::{Error, SubStatus};

/// A charge by the merchant the subscription names must move funds and
/// update the subscription, for a plain wallet merchant.
#[test]
fn charge_by_wallet_merchant_succeeds() {
    let s = Setup::new();
    let id = s.subscribe();
    s.client.charge(&s.merchant, &id);

    assert_eq!(s.sub(id).status, SubStatus::Active);
    assert_eq!(s.sub(id).total_charged, AMOUNT);
    assert_eq!(s.balance(&s.merchant), AMOUNT);
}

/// A contract-account merchant (a C... address) is treated exactly like a
/// wallet merchant: its forwarded `charge` call succeeds because the
/// subscription names that contract.
#[test]
fn charge_by_contract_merchant_succeeds() {
    let s = Setup::new();
    let merchant = s.env.register(super::setup::MerchantContract, ());
    let merchant_client = super::setup::MerchantContractClient::new(&s.env, &merchant);
    let id = s.subscribe_with_merchant(&merchant);

    merchant_client.charge(&s.client.address, &id);

    let sub = s.sub(id);
    assert_eq!(sub.status, SubStatus::Active);
    assert_eq!(sub.merchant, merchant);
    assert_eq!(s.balance(&merchant), AMOUNT);
}

/// Only the merchant the subscription names may charge it; anyone else,
/// wallet or contract, is refused with NotMerchant.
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
fn charge_by_third_party_for_contract_merchant_fails() {
    let s = Setup::new();

    let merchant_contract = s.env.register(MerchantContract, ());
    let id = s.client.subscribe(
        &s.subscriber,
        &merchant_contract,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &0,
    );

    // A third party (not the merchant) cannot charge.
    let third_party = Address::generate(&s.env);
    expect_err(
        s.client.try_charge(&third_party, &id),
        Error::NotMerchant,
    );
    // No funds should have moved.
    assert_eq!(s.client.get_subscription_by_id(&id).total_charged, 0);
fn charge_by_any_other_merchant_fails() {
    let s = Setup::new();
    let id = s.subscribe();
    let stranger = Address::generate(&s.env);

    expect_err(
        s.client.try_charge(&stranger, &id),
        Error::NotMerchant,
    );
    assert_eq!(s.sub(id).total_charged, 0);
    assert_eq!(s.balance(&s.merchant), 0);
}

/// A charge that brings `total_charged` to `total_cap` marks the
/// subscription Exhausted, and the exhausted subscription leaves the plan
/// index so the plan views only list open subscriptions.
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
fn charge_to_exhaustion_removes_subscription_from_plan_index() {
    // With a cap equal to one period the second charge must fail.
    let s = Setup::new();
    let id = s.subscribe_with(AMOUNT, INTERVAL, AMOUNT);

    // First charge exhausts the subscription.
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::Exhausted);

    // A subsequent charge fails because the subscription is exhausted.
    s.advance(INTERVAL);
    expect_err(
        s.client.try_charge(&s.merchant, &id),
        Error::SubscriptionExhausted,
    );
    assert_eq!(s.sub(id).total_charged, AMOUNT);
    let s = Setup::new();
    let plans = PlanContractClient::new(&s.env, &s.env.register(PlanContract, ()));
    plans.initialize(&s.admin);
    s.client.set_plan_contract(&s.admin, &plans.address);
    let plan_id = plans.create_plan(
        &s.merchant,
        &String::from_str(&s.env, "Pro"),
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &None,
    );
    // A cap of exactly one period, so a single charge exhausts.
    let id = s.client.subscribe(
        &s.subscriber,
        &s.merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &AMOUNT,
        &plan_id,
        &0,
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
    // Before the charge the subscription is indexed under its plan.
    assert_eq!(s.client.count_by_plan(&plan_id), 1);
    assert_eq!(s.client.get_by_plan(&plan_id).len(), 1);

    s.client.charge(&s.merchant, &id);

    assert_eq!(s.sub(id).status, SubStatus::Exhausted);
    // Exhausted subscriptions no longer appear in the plan views.
    assert_eq!(s.client.count_by_plan(&plan_id), 0);
    assert_eq!(s.client.get_by_plan(&plan_id).len(), 0);
    assert_eq!(s.client.get_by_plan_page(&plan_id, &0, &10).len(), 0);
}
