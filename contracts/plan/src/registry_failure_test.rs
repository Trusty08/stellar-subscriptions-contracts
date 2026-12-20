//! `create_plan` stores the plan, indexes it, and only then calls the
//! linked registry; it looks like a failed registry call would leave behind
//! a plan that was never counted. It doesn't: Soroban rolls back every
//! storage write made during an invocation that returns an `Err`, so
//! `create_plan` returning `Err(RegistryUpdateFailed)` undoes its own writes
//! too, including the id it reserved. These tests prove that holds, using a
//! registry stub whose failure is a one-shot toggle rather than the real
//! registry crate's permanent per-id mark, so a retry after the toggle is
//! lifted can be observed to succeed with the same id the failed attempt
//! would have used.

use soroban_sdk::{
    contract, contractimpl, symbol_short,
    testutils::{Address as _, Events as _},
    Address, Env, String,
};

use crate::{PlanContract, PlanContractClient};

#[contract]
struct FailingRegistry;

#[contractimpl]
impl FailingRegistry {
    pub fn set_should_fail(env: Env, should_fail: bool) {
        env.storage()
            .instance()
            .set(&symbol_short!("fail"), &should_fail);
    }

    // Matches `RegistryInterface::register_plan`'s signature exactly, so a
    // `FailingRegistry` instance can stand in for a real registry contract.
    pub fn register_plan(env: Env, plan_id: u64) {
        let should_fail: bool = env
            .storage()
            .instance()
            .get(&symbol_short!("fail"))
            .unwrap_or(false);
        if should_fail {
            panic!("registry rejected plan {}", plan_id);
        }
    }
}

struct Linked {
    env: Env,
    plans: PlanContractClient<'static>,
    merchant: Address,
    token: Address,
}

impl Linked {
    fn new(registry_should_fail: bool) -> Self {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let plans = PlanContractClient::new(&env, &env.register(PlanContract, ()));
        let registry_address = env.register(FailingRegistry, ());
        FailingRegistryClient::new(&env, &registry_address)
            .set_should_fail(&registry_should_fail);
        plans.initialize(&admin);
        plans.set_registry(&admin, &registry_address);
        Linked {
            merchant: Address::generate(&env),
            token: Address::generate(&env),
            env,
            plans,
        }
    }

    fn set_registry_should_fail(&self, should_fail: bool) {
        FailingRegistryClient::new(&self.env, &self.plans.get_registry().unwrap())
            .set_should_fail(&should_fail);
    }

    fn try_create(&self) -> Result<Result<u64, crate::Error>, Result<soroban_sdk::Error, soroban_sdk::InvokeError>> {
        self.plans.try_create_plan(
            &self.merchant,
            &String::from_str(&self.env, "Pro"),
            &self.token,
            &500,
            &17_280,
            &6_000,
            &None,
        )
    }
}

#[test]
fn failed_registry_call_leaves_no_plan_behind() {
    let l = Linked::new(true);
    match l.try_create() {
        Err(Ok(crate::Error::RegistryUpdateFailed)) => {}
        other => panic!("expected RegistryUpdateFailed, got {other:?}"),
    }

    // Nothing was actually stored: a merchant lookup after the failed
    // attempt returns no plans at all.
    assert_eq!(l.plans.get_plans_by_merchant(&l.merchant).len(), 0);
}

#[test]
fn failed_registry_call_emits_no_plan_created_event() {
    let l = Linked::new(true);
    let _ = l.try_create();
    assert!(l
        .env
        .events()
        .all()
        .filter_by_contract(&l.plans.address)
        .is_empty());
}

#[test]
fn next_successful_plan_gets_the_expected_id_after_a_failed_attempt() {
    let l = Linked::new(true);
    let _ = l.try_create();

    // The failed attempt rolled back entirely, including the id it
    // reserved, so the next (successful) call gets id 1, not 2.
    l.set_registry_should_fail(false);
    let id = l.plans.create_plan(
        &l.merchant,
        &String::from_str(&l.env, "Pro"),
        &l.token,
        &500,
        &17_280,
        &6_000,
        &None,
    );
    assert_eq!(id, 1);
    assert_eq!(l.plans.get_plans_by_merchant(&l.merchant).len(), 1);
}
