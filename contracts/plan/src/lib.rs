#![no_std]
#![warn(missing_docs)]
//! # Plan Contract
//!
//! Merchants publish reusable billing terms — token, amount, interval and a
//! suggested cap — that subscribers subscribe to. A plan only describes
//! terms; it never moves funds and holds no authority over subscriptions.
//! Deactivating a plan stops new subscriptions to it and leaves existing
//! ones exactly as their subscribers authorized them.

mod errors;
#[cfg(test)]
mod registry_failure_test;
#[cfg(test)]
mod registry_integration_test;
mod storage;
mod types;

pub use errors::Error;
pub use types::Plan;

use soroban_sdk::{
    contract, contractclient, contractevent, contractimpl, Address, Env, String, Vec,
};
use storage::DataKey;

/// Version of this contract, bumped on each incompatible change.
pub const VERSION: u32 = 1;

/// Longest accepted plan name, in bytes.
pub const MAX_NAME_LEN: u32 = 64;

/// Largest page a paginated getter will return in one call.
///
/// Set to 50 — reading more than ~50 persistent entries in a single
/// Soroban transaction exceeds the per-transaction instruction budget.
pub const MAX_PAGE_SIZE: u32 = 50;
/// Longest accepted plan description, in bytes.
pub const MAX_DESCRIPTION_LEN: u32 = 256;

// `contractclient`, `contractevent`, `contract` and `contractimpl` each emit
// extra sibling items (companion clients, topic/publish machinery,
// registration shims) alongside the item they're attached to. An
// `#[allow(missing_docs)]` on just that item doesn't cover those siblings,
// since they're new top-level items the macro emits next to it, not
// descendants of it — so the warnings showed up anyway. A module-level
// `allow` does cover everything emitted lexically inside it, hand-written or
// macro-generated, which is what's used here; the hand-written doc comments
// below are kept for humans reading the source.
#[allow(missing_docs)]
#[contractclient(name = "RegistryClient")]
pub trait RegistryInterface {
    /// Count a plan created by this contract. Returns the registry's error
    /// when it refuses, so a failed count surfaces as
    /// `RegistryUpdateFailed` here.
    fn register_plan(env: Env, plan_id: u64) -> Result<(), crate::Error>;
}
mod generated {
    use super::*;

    /// The one registry call this contract makes.
    #[contractclient(name = "RegistryClient")]
    pub trait RegistryInterface {
        /// Count a plan created by this contract.
        fn register_plan(env: Env, plan_id: u64);
    }

    /// A merchant published a plan.
    #[contractevent]
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct PlanCreated {
    /// Id of the plan that was created.
    #[topic]
    pub plan_id: u64,
    /// Merchant who created the plan.
    #[topic]
    pub merchant: Address,
    /// The plan's name.
    pub name: String,
    /// Token the plan bills in.
    pub token: Address,
    /// Amount charged per interval.
    pub amount_per_period: i128,
    /// Billing interval, in ledgers.
    pub interval_ledgers: u32,
    /// Suggested cap for subscribers.
    pub default_cap: i128,
    /// Ledger sequence at which the plan was created.
    pub created_at: u32,
    /// Optional human-readable description of the plan.
    pub description: Option<String>,
}

/// A merchant re-enabled a deactivated plan.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanReactivated {
    /// Id of the plan that was reactivated.
    #[topic]
    pub plan_id: u64,
    /// Merchant who reactivated the plan.
    #[topic]
    pub merchant: Address,
}

/// A merchant withdrew a plan from new subscriptions.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanDeactivated {
    /// Id of the plan that was deactivated.
    #[topic]
    pub plan_id: u64,
    /// Merchant who deactivated the plan.
    #[topic]
    pub merchant: Address,
}

/// A merchant set, changed, or cleared a plan's description.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanDescriptionUpdated {
    /// Id of the plan that was updated.
    #[topic]
    pub plan_id: u64,
    /// Merchant who updated the plan.
    #[topic]
    pub merchant: Address,
    /// The new description, or `None` if it was cleared.
    pub description: Option<String>,
}

/// The admin linked the registry this contract counts every new plan in.
/// Emitted once, by `set_registry`, with the linked registry's address.
// See the `#[allow(missing_docs)]` note on `PlanCreated` above.
#[allow(missing_docs)]
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryLinked {
    /// Admin who performed the link.
    #[topic]
    pub admin: Address,
    /// The registry that was linked.
    #[topic]
    pub registry: Address,
}

/// The plan contract's entry point.
#[contract]
pub struct PlanContract;

#[contractimpl]
impl PlanContract {
    /// Set the admin. Callable once. The admin can only link the registry.
    pub fn initialize(env: Env, admin: Address) -> Result<(), Error> {
        if storage::has_admin(&env) {
            return Err(Error::AlreadyInitialized);
        }
        admin.require_auth();
        storage::write_admin(&env, &admin);
        storage::bump_instance(&env);
        Ok(())
    }

    /// Admin links the registry every new plan is counted in. Once only, and
    /// only before the first plan, so the registry never misses one.
    pub fn set_registry(env: Env, admin: Address, registry: Address) -> Result<(), Error> {
        let stored = storage::read_admin(&env)?;
        admin.require_auth();
        if stored != admin {
            return Err(Error::Unauthorized);
        }
        if storage::read_registry(&env).is_some() || storage::has_plans(&env) {
            return Err(Error::AlreadyConfigured);
        }
        storage::write_registry(&env, &registry);
        storage::bump_instance(&env);
        RegistryLinked { admin, registry }.publish(&env);
        Ok(())
    }

    /// The linked registry, if one has been set.
    pub fn get_registry(env: Env) -> Option<Address> {
        storage::read_registry(&env)
    }

    /// Get the admin address.
    pub fn get_admin(env: Env) -> Result<Address, Error> {
        storage::read_admin(&env)
    }

    /// Version of this contract.
    pub fn version() -> u32 {
        VERSION
    }

    /// Publish a plan. Requires the merchant's signature. The plan is active
    /// immediately.
    pub fn create_plan(
        env: Env,
        merchant: Address,
        name: String,
        token: Address,
        amount_per_period: i128,
        interval_ledgers: u32,
        default_cap: i128,
        description: Option<String>,
    ) -> Result<u64, Error> {
        storage::read_admin(&env)?;
        merchant.require_auth();

        if name.is_empty() || name.len() > MAX_NAME_LEN {
            return Err(Error::InvalidName);
        }
        if let Some(ref desc) = description {
            if desc.len() > MAX_DESCRIPTION_LEN {
                return Err(Error::InvalidDescription);
            }
        }
        if amount_per_period <= 0 {
            return Err(Error::InvalidAmount);
        }
        if interval_ledgers == 0 {
            return Err(Error::InvalidInterval);
        }
        if default_cap < amount_per_period {
            return Err(Error::InvalidCap);
        }

        let id = storage::take_next_id(&env)?;
        let plan = Plan {
            id,
            merchant,
            name,
            token,
            amount_per_period,
            interval_ledgers,
            default_cap,
            description: description.clone(),
            subscriber_count: 0,
            active: true,
            created_at: env.ledger().sequence(),
        };
        storage::write_plan(&env, &plan);
        storage::push_index(&env, DataKey::ByMerchant(plan.merchant.clone()), id);
        storage::push_index(&env, DataKey::AllPlans, id);
        storage::push_index(&env, DataKey::ByToken(plan.token.clone()), id);

        if let Some(registry) = storage::read_registry(&env) {
            let counted = RegistryClient::new(&env, &registry).try_register_plan(&id);
            if !matches!(counted, Ok(Ok(()))) {
                return Err(Error::RegistryUpdateFailed);
            }
        }

        storage::bump_instance(&env);
        PlanCreated {
            plan_id: id,
            merchant: plan.merchant,
            name: plan.name,
            token: plan.token,
            amount_per_period,
            interval_ledgers,
            default_cap,
            created_at: plan.created_at,
            description,
        }
        .publish(&env);
        Ok(id)
    }

    /// Replace a plan's description. Requires the signature of the merchant
    /// who created the plan. Pass `None` to clear it.
    ///
    /// # Deprecated
    ///
    /// Duplicate of [`Self::update_plan_description`], kept only so existing
    /// callers don't break. Use `update_plan_description` instead.
    #[deprecated(note = "use update_plan_description instead")]
    pub fn set_plan_description(
        env: Env,
        merchant: Address,
        plan_id: u64,
        description: Option<String>,
    ) -> Result<(), Error> {
        Self::update_plan_description(env, merchant, plan_id, description)
    }

    /// Replace a plan's description. Requires the signature of the merchant
    /// who created the plan. Pass `None` to clear it.
    pub fn update_plan_description(
        env: Env,
        merchant: Address,
        plan_id: u64,
        description: Option<String>,
    ) -> Result<(), Error> {
        merchant.require_auth();
        let mut plan = storage::read_plan(&env, plan_id)?;
        if plan.merchant != merchant {
            return Err(Error::NotPlanMerchant);
        }
        if let Some(ref desc) = description {
            if desc.len() > MAX_DESCRIPTION_LEN {
                return Err(Error::InvalidDescription);
            }
        }

        plan.description = description.clone();
        storage::write_plan(&env, &plan);
        storage::bump_instance(&env);
        PlanDescriptionUpdated {
            plan_id,
            merchant,
            description,
        }
        .publish(&env);
        Ok(())
    }

    /// Number of subscriptions that have been created against a plan.
    pub fn get_plan_subscriber_count(env: Env, plan_id: u64) -> Result<u64, Error> {
        let plan = storage::read_plan(&env, plan_id)?;
        Ok(plan.subscriber_count)
    }

    /// Increment a plan's subscriber count. Called by the subscription
    /// contract when a subscription is created against the plan.
    pub fn increment_subscriber_count(env: Env, plan_id: u64) -> Result<(), Error> {
        storage::bump_subscriber_count(&env, plan_id)?;
        storage::bump_instance(&env);
        Ok(())
    }

    /// Stop accepting new subscriptions to a plan. Requires the signature of
    /// the merchant who created it. Reversible via [`Self::reactivate_plan`].
    pub fn deactivate_plan(env: Env, merchant: Address, plan_id: u64) -> Result<(), Error> {
        merchant.require_auth();
        let mut plan = storage::read_plan(&env, plan_id)?;
        if plan.merchant != merchant {
            return Err(Error::NotPlanMerchant);
        }
        if !plan.active {
            return Err(Error::PlanAlreadyInactive);
        }

        plan.active = false;
        storage::write_plan(&env, &plan);
        storage::bump_instance(&env);
        PlanDeactivated { plan_id, merchant }.publish(&env);
        Ok(())
    }

    /// Re-enable a deactivated plan so it accepts new subscriptions again.
    /// Requires the signature of the merchant who created it.
    pub fn reactivate_plan(env: Env, merchant: Address, plan_id: u64) -> Result<(), Error> {
        merchant.require_auth();
        let mut plan = storage::read_plan(&env, plan_id)?;
        if plan.merchant != merchant {
            return Err(Error::NotPlanMerchant);
        }
        if plan.active {
            return Err(Error::PlanAlreadyActive);
        }

        plan.active = true;
        storage::write_plan(&env, &plan);
        storage::bump_instance(&env);
        PlanReactivated { plan_id, merchant }.publish(&env);
        Ok(())
    }

    /// Look up a plan by id.
    pub fn get_plan(env: Env, plan_id: u64) -> Result<Plan, Error> {
        storage::read_plan(&env, plan_id)
    }

    /// Every plan a merchant created, active or not, oldest first.
    ///
    /// # Deprecated
    ///
    /// Reads every plan a merchant has ever created with no bound, which
    /// exceeds the per-transaction instruction budget at scale. Use
    /// [`Self::get_plans_by_merchant_page`].
    #[deprecated(note = "use get_plans_by_merchant_page to stay within the instruction budget")]
    pub fn get_plans_by_merchant(env: Env, merchant: Address) -> Result<Vec<Plan>, Error> {
        let mut out = Vec::new(&env);
        for id in storage::read_index(&env, &DataKey::ByMerchant(merchant)).iter() {
            out.push_back(storage::read_plan(&env, id)?);
        }
        Ok(out)
    }

    /// Every plan still accepting subscriptions, oldest first.
    ///
    /// # Deprecated
    ///
    /// Reads and filters every plan, which exceeds the per-transaction
    /// instruction budget at scale. Use [`Self::get_active_plans_page`].
    #[deprecated(note = "use get_active_plans_page to stay within the instruction budget")]
    pub fn get_active_plans(env: Env) -> Result<Vec<Plan>, Error> {
        let mut out = Vec::new(&env);
        for id in storage::read_index(&env, &DataKey::AllPlans).iter() {
            let plan = storage::read_plan(&env, id)?;
            if plan.active {
                out.push_back(plan);
            }
        }
        Ok(out)
    }

    /// A bounded page of plans still accepting subscriptions, oldest first.
    ///
    /// Scans `AllPlans` from position `start` (a raw index into *all* plans,
    /// active and inactive alike) and returns at most `limit` **active** plans.
    ///
    /// # Cursor semantics
    ///
    /// Because `start` indexes all plans but `limit` counts only active ones, the
    /// number of results returned is not the right increment for `start`. Instead,
    /// use the `u32` returned as the first element of the tuple: it is the raw
    /// index to pass as `start` on the next call. When it equals `u32::MAX` the
    /// scan has reached the end of the list and there are no more pages.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPageSize`] when `limit == 0` or `limit > MAX_PAGE_SIZE`.
    pub fn get_active_plans_page(
        env: Env,
        start: u32,
        limit: u32,
    ) -> Result<(u32, Vec<Plan>), Error> {
        if limit == 0 || limit > MAX_PAGE_SIZE {
            return Err(Error::InvalidPageSize);
        }
        let mut out = Vec::new(&env);
        let ids = storage::read_index(&env, &DataKey::AllPlans);
        let len = ids.len();
        let mut i = start;
        while i < len {
            if out.len() >= limit {
                break;
            }
            let plan = storage::read_plan(&env, ids.get(i).ok_or(Error::PlanNotFound)?)?;
            if plan.active {
                out.push_back(plan);
            }
            i += 1;
        }
        // next_start: if we consumed all entries, signal end with u32::MAX
        let next_start = if i >= len { u32::MAX } else { i };
        Ok((next_start, out))
    }

    /// Every active plan a merchant created, oldest first.
    ///
    /// # Deprecated
    ///
    /// Reads every plan a merchant has ever created with no bound, which
    /// exceeds the per-transaction instruction budget at scale. Use
    /// [`Self::get_active_plans_by_merchant_page`].
    #[deprecated(
        note = "use get_active_plans_by_merchant_page to stay within the instruction budget"
    )]
    pub fn get_active_plans_by_merchant(
        env: Env,
        merchant: Address,
    ) -> Result<Vec<Plan>, Error> {
        let mut out = Vec::new(&env);
        for id in storage::read_index(&env, &DataKey::ByMerchant(merchant)).iter() {
            let plan = storage::read_plan(&env, id)?;
            if plan.active {
                out.push_back(plan);
            }
        }
        Ok(out)
    }

    /// A bounded page of a merchant's plans, active or not, oldest first.
    pub fn get_plans_by_merchant_page(
        env: Env,
        merchant: Address,
        start: u32,
        limit: u32,
    ) -> Result<Vec<Plan>, Error> {
        if limit == 0 || limit > MAX_PAGE_SIZE {
            return Err(Error::InvalidPageSize);
        }
        let mut out = Vec::new(&env);
        let ids = storage::read_index(&env, &DataKey::ByMerchant(merchant));
        let end = start.checked_add(limit).ok_or(Error::Overflow)?;
        let len = ids.len();
        for i in start..end.min(len) {
            out.push_back(storage::read_plan(&env, ids.get(i).ok_or(Error::PlanNotFound)?)?);
        }
        Ok(out)
    }

    /// A bounded page of a merchant's plans still accepting subscriptions,
    /// oldest first. Scans the merchant's index from `start` and returns at
    /// most `limit` active plans.
    pub fn get_active_plans_by_merchant_page(
        env: Env,
        merchant: Address,
        start: u32,
        limit: u32,
    ) -> Result<Vec<Plan>, Error> {
        if limit == 0 || limit > MAX_PAGE_SIZE {
            return Err(Error::InvalidPageSize);
        }
        let mut out = Vec::new(&env);
        let ids = storage::read_index(&env, &DataKey::ByMerchant(merchant));
        let len = ids.len();
        for i in start..len {
            if out.len() >= limit {
                break;
            }
            let plan = storage::read_plan(&env, ids.get(i).ok_or(Error::PlanNotFound)?)?;
            if plan.active {
                out.push_back(plan);
            }
        }
        Ok(out)
    }

    /// Count of plans billed in a token.
    pub fn get_plan_count(env: Env, token: Address) -> u32 {
        storage::read_index(&env, &DataKey::ByToken(token)).len()
    }

    /// Plans billed in a token, oldest first. Returns up to `limit` plans
    /// starting at offset `offset`.
    ///
    /// If `offset` is at or beyond the number of plans for the token, an
    /// empty vector is returned (no error). This is documented behavior.
    pub fn get_plans_by_token(
        env: Env,
        token: Address,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Plan>, Error> {
        if limit == 0 || limit > MAX_PAGE_SIZE {
            return Err(Error::InvalidPageSize);
        }
        let mut out = Vec::new(&env);
        let ids = storage::read_index(&env, &DataKey::ByToken(token));
        let end = offset.checked_add(limit).ok_or(Error::Overflow)?;
        let len = ids.len();
        if offset >= len {
            return Ok(Vec::new(&env));
        }
        for i in offset..end.min(len) {
            out.push_back(storage::read_plan(&env, ids.get(i).ok_or(Error::PlanNotFound)?)?);
        }
        Ok(out)
    }
    }
}

pub use generated::{
    PlanContract, PlanContractClient, PlanCreated, PlanDeactivated, PlanDescriptionUpdated,
    PlanReactivated, RegistryClient, RegistryInterface,
};

#[cfg(test)]
mod test;

#[cfg(test)]
mod errors_json_test;

#[cfg(test)]
mod registry_integration_test;

#[cfg(test)]
mod version_test;
