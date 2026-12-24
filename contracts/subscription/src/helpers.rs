//! Internal helpers of `SubscriptionContract`, moved verbatim out of `lib.rs`.
//! A plain (non-`contractimpl`) impl block, so none are contract entry points.

use crate::interfaces::{PlanClient, RegistryClient};
use crate::storage::{self, DataKey};
use crate::{Error, Subscription, SubscriptionContract, MAX_LIST_SIZE};
use soroban_sdk::{Address, Env, Vec};

impl SubscriptionContract {
    pub(crate) fn require_admin(env: &Env, admin: &Address) -> Result<(), Error> {
        let stored = storage::read_admin(env)?;
        admin.require_auth();
        if stored != *admin {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }

    /// Require the subscriber's signature and that they own the
    /// subscription.
    pub(crate) fn load_for_subscriber(
        env: &Env,
        subscriber: &Address,
        subscription_id: u64,
    ) -> Result<Subscription, Error> {
        subscriber.require_auth();
        let sub = storage::read_sub(env, subscription_id)?;
        if sub.subscriber != *subscriber {
            return Err(Error::NotSubscriber);
        }
        Ok(sub)
    }

    /// A subscription to a plan must be for exactly that plan's terms, and
    /// the plan must still be accepting subscribers.
    pub(crate) fn check_plan(
        env: &Env,
        plan_id: u64,
        merchant: &Address,
        token: &Address,
        amount_per_period: i128,
        interval_ledgers: u32,
    ) -> Result<(), Error> {
        let plan_contract = storage::read_plan_contract(env).ok_or(Error::PlanContractNotSet)?;
        let plan = match PlanClient::new(env, &plan_contract).try_get_plan(&plan_id) {
            Ok(Ok(plan)) => plan,
            _ => return Err(Error::PlanNotFound),
        };
        if !plan.active {
            return Err(Error::PlanInactive);
        }
        if plan.merchant != *merchant
            || plan.token != *token
            || plan.amount_per_period != amount_per_period
            || plan.interval_ledgers != interval_ledgers
        {
            return Err(Error::PlanMismatch);
        }
        Ok(())
    }

    /// Mirror a subscription's total and status into the linked registry.
    /// A no-op when no registry is linked.
    pub(crate) fn report(env: &Env, sub: &Subscription) -> Result<(), Error> {
        let Some(registry) = storage::read_registry(env) else {
            return Ok(());
        };
        let updated = RegistryClient::new(env, &registry).try_update_subscription(
            &sub.id,
            &sub.total_charged,
            &(sub.status as u32),
        );
        if !matches!(updated, Ok(Ok(()))) {
            return Err(Error::RegistryUpdateFailed);
        }
        Ok(())
    }

    pub(crate) fn load_indexed(env: &Env, key: &DataKey) -> Result<Vec<Subscription>, Error> {
        let ids = storage::read_index(env, key);
        if ids.len() > MAX_LIST_SIZE {
            return Err(Error::ListTooLarge);
        }
        let mut out = Vec::new(env);
        for id in ids.iter() {
            out.push_back(storage::read_sub(env, id)?);
        }
        Ok(out)
    }

    /// Paginated variant of `load_indexed`. A `limit` of 0 returns an empty
    /// vector, consistently across every paginated view.
    pub(crate) fn load_indexed_page(
        env: &Env,
        key: &DataKey,
        start: u32,
        limit: u32,
    ) -> Result<Vec<Subscription>, Error> {
        if limit > MAX_PAGE_SIZE {
            return Err(Error::PageTooLarge);
        }
        let mut out = Vec::new(env);
        let ids = storage::read_index(env, key);
        let len = ids.len();
        if start >= len || limit == 0 {
            return Ok(out);
        }
        let end = start.saturating_add(limit).min(len);
        for i in start..end {
            out.push_back(storage::read_sub(env, ids.get_unchecked(i))?);
        }
        Ok(out)
    }
}
//! Internal helpers of `SubscriptionContract`.
//!
//! The helpers themselves live in the private `impl SubscriptionContract`
//! block at the bottom of `lib.rs`, next to the entry points that call
//! them, so the contract's status-reporting logic (`report`, which mirrors
//! totals and status into the linked registry) stays in one place.
