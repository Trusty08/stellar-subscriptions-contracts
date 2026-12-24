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
//! End to end against a real registry contract: `merchant_end` reports
//! `MerchantEnded` (4) and is mirrored, and a subscriber's later `cancel`
//! of that merchant-ended subscription is mirrored as `Cancelled` (2)
//! instead of being refused with `AlreadyFinal` (issue #391).

extern crate std;

use plan::{PlanContract, PlanContractClient};
use registry::{
    RegistryContract, RegistryContractClient, STATUS_ACTIVE, STATUS_CANCELLED,
    STATUS_MERCHANT_ENDED,
};
use soroban_sdk::{
    testutils::{Address as _, Events as _, Register as _},
    String,
};

use super::setup::{Setup, AMOUNT, CAP, INTERVAL};
use crate::{events::Cancelled, SubStatus};

/// Everything linked: subscription contract, plan contract and registry, the
/// way scripts/deploy.sh wires them up.
struct Linked {
    s: Setup,
    plans: PlanContractClient<'static>,
    index: RegistryContractClient<'static>,
}

fn linked() -> Linked {
    let s = Setup::new();
    let plans = PlanContractClient::new(&s.env, &s.env.register(PlanContract, ()));
    let index = RegistryContractClient::new(&s.env, &s.env.register(RegistryContract, ()));

    plans.initialize(&s.admin);
    index.initialize(&s.admin);
    index.set_writers(&s.admin, &s.client.address, &plans.address);
    s.client.set_plan_contract(&s.admin, &plans.address);
    s.client.set_registry(&s.admin, &index.address);

    Linked { s, plans, index }
}

impl Linked {
    fn subscribe(&self) -> u64 {
        self.s.subscribe()
    }

    fn create_plan(&self) -> u64 {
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

    /// Subscribe against `plan_id` with the plan's exact terms and a cap of
    /// exactly one period, so a single charge exhausts the subscription.
    fn subscribe_to_plan_one_period(&self, plan_id: u64) -> u64 {
        self.s.client.subscribe(
            &self.s.subscriber,
            &self.s.merchant,
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &AMOUNT,
            &plan_id,
            &0,
        )
    }

    /// Ids of the subscriptions a plan view returns.
    fn plan_view_ids(&self, plan_id: u64) -> std::vec::Vec<u64> {
        self.s
            .client
            .get_by_plan(&plan_id)
            .iter()
            .map(|sub| sub.id)
            .collect()
    }
}

struct FullLinked {
    s: Setup,
    index: RegistryContractClient<'static>,
    plans: PlanContractClient<'static>,
    plan_id: u64,
}

/// Deploys all three contracts (subscription, plan, registry) and links them.
/// Creates one default plan matching Setup's AMOUNT/INTERVAL/CAP/token/merchant.
fn linked_with_plan() -> FullLinked {
    let s = Setup::new();

    let plans = PlanContractClient::new(&s.env, &s.env.register(PlanContract, ()));
    plans.initialize(&s.admin);
    s.client.set_plan_contract(&s.admin, &plans.address);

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
    index.set_writers(&s.admin, &s.client.address, &plans.address);
    s.client.set_registry(&s.admin, &index.address);

    let plan_id = plans.create_plan(
        &s.merchant,
        &String::from_str(&s.env, "Default"),
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &None,
    );

    FullLinked {
        s,
        index,
        plans,
        plan_id,
    }
}

impl FullLinked {
    /// Subscribe to the default plan.
    fn subscribe(&self) -> u64 {
        self.s.client.subscribe(
            &self.s.subscriber,
            &self.s.merchant,
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        )
    }

    /// Subscribe against `plan_id`, choosing the subscriber's own cap.
    fn subscribe_to_plan(&self, plan_id: u64, cap: i128) -> u64 {
            &self.plan_id,
            &0,
        )
    }

    /// Subscribe to an arbitrary plan id.
    fn subscribe_to_plan(&self, plan_id: u64) -> u64 {
        self.s.client.subscribe(
            &self.s.subscriber,
            &self.s.merchant,
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &cap,
            &CAP,
            &plan_id,
            &0,
        )
    }

    /// Create a new plan via the plan contract and return its id.
    fn create_plan(&self) -> u64 {
        self.plans.create_plan(
            &self.s.merchant,
            &String::from_str(&self.s.env, "Extra"),
            &self.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        )
    }

    /// Exhaust a subscription by charging it until total_charged == total_cap.
    fn exhaust(&self, id: u64) {
        loop {
            let sub = self.s.client.get_subscription_by_id(&id);
            if sub.total_charged >= sub.total_cap {
                break;
            }
            self.s.client.charge(&self.s.merchant, &id);
            self.s.advance(INTERVAL);
        }
    }
}

#[test]
fn merchant_end_is_mirrored_in_the_registry_as_status_4() {
    let l = linked();
    let id = l.s.subscribe();
    let id = l.subscribe();
    assert_eq!(l.index.get_subscription_record(&id).status, STATUS_ACTIVE);

    // Must not fail with RegistryUpdateFailed.
    l.s.client.merchant_end(&l.s.merchant, &id);

    assert_eq!(STATUS_MERCHANT_ENDED, 4);
    assert_eq!(
        l.index.get_subscription_record(&id).status,
        STATUS_MERCHANT_ENDED
    );
    assert_eq!(l.index.get_stats().active_subscriptions, 0);
        STATUS_MERCHANT_ENDED
    );
    assert_eq!(l.index.get_stats().active_subscriptions, 0);
}

#[test]
fn cancelling_a_merchant_ended_subscription_is_mirrored_as_cancelled() {
    let l = linked();
    let id = l.subscribe();
    l.s.client.merchant_end(&l.s.merchant, &id);
    assert_eq!(
        l.index.get_subscription_record(&id).status,
        STATUS_MERCHANT_ENDED
    );
    assert_eq!(index.get_stats().active_subscriptions, 0);

    // The subscriber cancels the merchant-ended subscription to trigger the
    // allowance clean-up. This must not end with the contracts disagreeing:
    // before issue #391 the registry refused the 4 -> 2 report with
    // AlreadyFinal, so the subscription contract kept status Cancelled while
    // the registry kept MerchantEnded, and the Cancelled event carried
    // registry_updated: false.
    let now = l.s.ledger();
    l.s.client.cancel(&l.s.subscriber, &id);

    assert_eq!(l.s.sub(id).status, SubStatus::Cancelled);
    assert_eq!(l.index.get_subscription_record(&id).status, STATUS_CANCELLED);
    assert_eq!(l.index.get_stats().active_subscriptions, 0);
    assert_eq!(l.index.get_stats().total_subscriptions, 1);

    // The cancellation is listed under the Cancelled status index.
    let cancelled = l
        .index
        .get_sub_records_by_status(&STATUS_CANCELLED, &0, &10);
    assert_eq!(cancelled.len(), 1);
    assert_eq!(cancelled.get(0).unwrap(), id);

    // The cancel event reports that the registry recorded the change.
    let expected = Cancelled {
        subscription_id: id,
        subscriber: l.s.subscriber.clone(),
        ledger: now,
        total_charged: 0,
        unused_cap: CAP,
        allowance_updated: true,
        registry_updated: true,
    };
    assert!(l
        .s
        .env
        .events()
        .all()
        .filter_by_contract(&l.s.client.address)
        .contains(&expected.to_xdr(&l.s.env, &l.s.client.address)));
}

#[test]
fn merchant_ended_subscription_is_not_in_get_active_subscriptions() {
    let l = linked();
    let ended = l.s.subscribe();
    let kept = l.s.subscribe();
    let ended = l.subscribe();
    let kept = l.subscribe();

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
fn subscriber_count_tracks_active_subscribers_after_cancel() {
    let f = linked_with_plan();
    let cancelled = f.subscribe();
    let kept = f.subscribe();

    f.s.client.cancel(&f.s.subscriber, &cancelled);

    // The cancelled subscription is gone from the active registry listing.
    assert_eq!(f.index.get_stats().active_subscriptions, 1);
    assert!(f.index.get_active_subscriptions().contains(kept));
    // The plan-index count tracks only non-final subscriptions.
    assert_eq!(f.s.client.count_by_plan(&f.plan_id), 1);
    let l = linked();
    let plan = l.create_plan();
    let cancelled = l.subscribe_to_plan_one_period(plan);
    let kept = l.subscribe_to_plan_one_period(plan);
    assert_eq!(l.plans.get_plan(&plan).subscriber_count, 2);

    l.s.client.cancel(&l.s.subscriber, &cancelled);

    assert_eq!(l.plans.get_plan(&plan).subscriber_count, 1);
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
fn subscriber_count_tracks_active_subscribers_after_exhaustion() {
    let f = linked_with_plan();
    let exhausted = f.subscribe();
    let kept = f.subscribe();

    f.exhaust(exhausted);

    // Exhausted subscription is removed from active registry and plan index.
    assert_eq!(f.index.get_stats().active_subscriptions, 1);
    assert!(f.index.get_active_subscriptions().contains(kept));
    assert_eq!(f.s.client.count_by_plan(&f.plan_id), 1);
}

#[test]
fn subscriber_count_decrements_after_merchant_end() {
    let f = linked_with_plan();
    let ended = f.subscribe();
    let kept = f.subscribe();

    f.s.client.merchant_end(&f.s.merchant, &ended);

    // Ended subscription is removed from the active registry listing.
    assert_eq!(f.index.get_stats().active_subscriptions, 1);
    assert!(f.index.get_active_subscriptions().contains(kept));
    // The plan index no longer lists the ended subscription.
    assert_eq!(f.s.client.count_by_plan(&f.plan_id), 1);
    let l = linked();
    let plan = l.create_plan();
    let exhausted = l.subscribe_to_plan_one_period(plan);
    let kept = l.subscribe_to_plan_one_period(plan);
    assert_eq!(l.plans.get_plan(&plan).subscriber_count, 2);

    l.s.client.charge(&l.s.merchant, &exhausted);

    assert_eq!(l.s.sub(exhausted).status, SubStatus::Exhausted);
    assert_eq!(l.plans.get_plan(&plan).subscriber_count, 1);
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
    let f = linked_with_plan();
    let plan = f.create_plan();
    let ended = f.subscribe_to_plan(plan);
    let kept = f.subscribe_to_plan(plan);

    assert_eq!(f.s.client.count_by_plan(&plan), 2);
    assert!(f.s.client.get_by_plan(&plan).contains(ended));

    f.s.client.merchant_end(&f.s.merchant, &ended);

    // Registry mirroring still happens.
    assert_eq!(
        f.index.get_subscription_record(&ended).status,
    let l = linked();
    let plan = l.create_plan();
    let ended = l.subscribe_to_plan_one_period(plan);
    let kept = l.subscribe_to_plan_one_period(plan);

    assert_eq!(l.s.client.count_by_plan(&plan), 2);
    assert!(l.plan_view_ids(plan).contains(&ended));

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
    let by_plan = f.s.client.get_by_plan(&plan);
    assert!(!by_plan.contains(ended));
    assert!(by_plan.contains(kept));
    assert_eq!(f.s.client.count_by_plan(&plan), 1);

    let page = f.s.client.get_by_plan_page(&plan, &0, &10);
    assert!(!page.contains(ended));
    assert!(page.contains(kept));
    let by_plan = l.plan_view_ids(plan);
    assert!(!by_plan.contains(&ended));
    assert!(by_plan.contains(&kept));
    assert_eq!(l.s.client.count_by_plan(&plan), 1);

    let page: std::vec::Vec<u64> = l
        .s
        .client
        .get_by_plan_page(&plan, &0, &10)
        .iter()
        .map(|sub| sub.id)
        .collect();
    assert!(!page.contains(&ended));
    assert!(page.contains(&kept));
}

// ── Issue #390: registry_updated flag in MerchantEnded event ─────────────────

#[test]
fn merchant_end_emits_registry_updated_true_when_registry_accepts() {
    use soroban_sdk::testutils::Events as _;
    use soroban_sdk::Event;
    use crate::events::MerchantEnded;

    let (s, _index) = linked();
    let id = s.subscribe();
    s.client.charge(&s.merchant, &id);

    s.client.merchant_end(&s.merchant, &id);

    let events = s.env.events().all().filter_by_contract(&s.client.address);
    let sub = s.client.get_subscription_by_id(&id);
    assert_eq!(
        events,
        [MerchantEnded {
            subscription_id: id,
            merchant: s.merchant.clone(),
            token: s.token.address.clone(),
            amount_per_period: AMOUNT,
            total_charged: sub.total_charged,
            registry_updated: true,
        }
        .to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn merchant_end_emits_registry_updated_false_when_registry_refuses() {
    use soroban_sdk::testutils::Events as _;
    use soroban_sdk::Event;
    use crate::events::MerchantEnded;
    use super::mock_registry::{MockRegistry, MockRegistryClient};

    let s = Setup::new();
    // Link the mock registry and arm it to refuse the update.
    let mock = MockRegistryClient::new(&s.env, &s.env.register(MockRegistry, ()));
    s.client.set_registry(&s.admin, &mock.address);
    let id = s.subscribe();
    // Arm after subscribe so registration succeeds; only the update fails.
    mock.arm();

    // merchant_end must succeed despite the registry refusal.
    s.client.merchant_end(&s.merchant, &id);

    let events = s.env.events().all().filter_by_contract(&s.client.address);
    assert_eq!(
        events,
        [MerchantEnded {
            subscription_id: id,
            merchant: s.merchant.clone(),
            token: s.token.address.clone(),
            amount_per_period: AMOUNT,
            total_charged: 0,
            registry_updated: false,
        }
        .to_xdr(&s.env, &s.client.address)]
    );
}
