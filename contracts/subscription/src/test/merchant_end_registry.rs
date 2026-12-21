//! End to end: `merchant_end` reports `MerchantEnded` (4) to a real registry,
//! and the registry mirrors it instead of rejecting it as `InvalidStatus`.
//! Plan-linked subscriptions are also dropped from the plan index once they
//! reach any final status.

use plan::{PlanContract, PlanContractClient};
use registry::{RegistryContract, RegistryContractClient, STATUS_ACTIVE, STATUS_MERCHANT_ENDED};
use soroban_sdk::{testutils::Address as _, Address, String};

use super::setup::{Setup, AMOUNT, CAP, INTERVAL};

struct Linked {
    s: Setup,
    index: RegistryContractClient<'static>,
    plans: PlanContractClient<'static>,
}

/// Deploy and link the registry (for status mirroring) and the plan contract
/// (for subscriptions that carry a `plan_id`), the way scripts/deploy.sh does.
fn linked() -> Linked {
    let s = Setup::new();
    let plans = PlanContractClient::new(&s.env, &s.env.register(PlanContract, ()));
    let index = RegistryContractClient::new(&s.env, &s.env.register(RegistryContract, ()));

    plans.initialize(&s.admin);
    index.initialize(&s.admin);
    // The plan writer is not exercised here, so any address will do.
    index.set_writers(&s.admin, &s.client.address, &Address::generate(&s.env));
    s.client.set_plan_contract(&s.admin, &plans.address);
    s.client.set_registry(&s.admin, &index.address);

    Linked { s, index, plans }
}

impl Linked {
    /// A plan whose terms match the setup's default subscription exactly.
    fn plan(&self) -> u64 {
        self.plans.create_plan(
            &self.s.merchant,
            &String::from_str(&self.s.env, "Pro"),
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        )
    }

    /// Subscribe against `plan_id`, choosing the subscriber's own cap.
    fn subscribe_to_plan(&self, plan_id: u64, cap: i128) -> u64 {
        self.s.client.subscribe(
            &self.s.subscriber,
            &self.s.merchant,
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &cap,
            &plan_id,
            &0,
        )
    }
}

#[test]
fn merchant_end_is_mirrored_in_the_registry_as_status_4() {
    let l = linked();
    let id = l.s.subscribe();
    assert_eq!(l.index.get_subscription_record(&id).status, STATUS_ACTIVE);

    // Must not fail with RegistryUpdateFailed.
    l.s.client.merchant_end(&l.s.merchant, &id);

    assert_eq!(STATUS_MERCHANT_ENDED, 4);
    assert_eq!(
        l.index.get_subscription_record(&id).status,
        STATUS_MERCHANT_ENDED
    );
    assert_eq!(l.index.get_stats().active_subscriptions, 0);
}

#[test]
fn merchant_ended_subscription_is_not_in_get_active_subscriptions() {
    let l = linked();
    let ended = l.s.subscribe();
    let kept = l.s.subscribe();

    l.s.client.merchant_end(&l.s.merchant, &ended);

    let active = l.index.get_active_subscriptions();
    assert!(!active.contains(ended));
    assert!(active.contains(kept));
}

#[test]
fn plan_views_track_final_subscriptions_after_cancel() {
    let l = linked();
    let plan_id = l.plan();
    let cancelled = l.subscribe_to_plan(plan_id, CAP);
    let kept = l.subscribe_to_plan(plan_id, CAP);

    assert_eq!(l.s.client.count_by_plan(&plan_id), 2);

    l.s.client.cancel(&l.s.subscriber, &cancelled);

    assert_eq!(l.s.client.count_by_plan(&plan_id), 1);
    assert_eq!(l.index.get_stats().active_subscriptions, 1);
    assert!(l.index.get_active_subscriptions().contains(kept));
}

#[test]
fn plan_views_track_final_subscriptions_after_exhaustion() {
    let l = linked();
    let plan_id = l.plan();
    // A cap of exactly one period, so a single charge exhausts it.
    let exhausted = l.subscribe_to_plan(plan_id, AMOUNT);
    let kept = l.subscribe_to_plan(plan_id, CAP);

    assert_eq!(l.s.client.count_by_plan(&plan_id), 2);

    l.s.client.charge(&l.s.merchant, &exhausted);
    assert_eq!(l.s.sub(exhausted).status, crate::SubStatus::Exhausted);

    assert_eq!(l.s.client.count_by_plan(&plan_id), 1);
    assert_eq!(l.index.get_stats().active_subscriptions, 1);
    assert!(l.index.get_active_subscriptions().contains(kept));
}

#[test]
fn merchant_end_removes_subscription_from_plan_index() {
    let l = linked();
    let plan_id = l.plan();
    let ended = l.subscribe_to_plan(plan_id, CAP);
    let kept = l.subscribe_to_plan(plan_id, CAP);

    assert_eq!(l.s.client.count_by_plan(&plan_id), 2);
    assert!(l.s.client.get_by_plan(&plan_id).contains(ended));

    l.s.client.merchant_end(&l.s.merchant, &ended);

    // Registry mirroring still happens.
    assert_eq!(
        l.index.get_subscription_record(&ended).status,
        STATUS_MERCHANT_ENDED
    );

    // ...but the plan index no longer lists the ended subscription.
    let by_plan = l.s.client.get_by_plan(&plan_id);
    assert!(!by_plan.contains(ended));
    assert!(by_plan.contains(kept));
    assert_eq!(l.s.client.count_by_plan(&plan_id), 1);

    let page = l.s.client.get_by_plan_page(&plan_id, &0, &10);
    assert!(!page.contains(ended));
    assert!(page.contains(kept));
}
