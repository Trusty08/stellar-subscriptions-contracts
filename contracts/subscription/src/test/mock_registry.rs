//! A drop-in registry that works normally until it is armed to fail.
//!
//! Used to test that `cancel` (and other lifecycle calls) handle a registry
//! that refuses an update by reporting `registry_updated: false` in the event
//! rather than blocking the state change, and to observe the reports the
//! subscription contract sends: status codes follow the registry's
//! `STATUS_*` constants, with Active = 0.

use soroban_sdk::{contract, contractimpl, symbol_short, Address, Env};

use crate::Error;

/// A registry mock whose `register_subscription` and `update_subscription`
/// succeed until `arm()` is called, after which both refuse with an error.
///
/// It also stores the last reported record per subscription (status and
/// total charged) and tracks an `active_subscriptions` counter so tests can
/// assert on the registry state after lifecycle calls like `pause`/`resume`.
#[contract]
pub struct MockRegistry;

#[contractimpl]
impl MockRegistry {
    /// Arms the registry to refuse the next write call.
    pub fn arm(env: Env) {
        env.storage().instance().set(&symbol_short!("armed"), &true);
    }

    fn is_armed(env: &Env) -> bool {
        env.storage()
            .instance()
            .get::<_, bool>(&symbol_short!("armed"))
            .unwrap_or(false)
    }

    fn status_key(subscription_id: u64) -> (soroban_sdk::Symbol, u64) {
        (symbol_short!("status"), subscription_id)
    }

    fn charged_key(subscription_id: u64) -> (soroban_sdk::Symbol, u64) {
        (symbol_short!("charged"), subscription_id)
    }

    fn active(env: &Env) -> u32 {
        env.storage()
            .instance()
            .get::<_, u32>(&symbol_short!("active"))
            .unwrap_or(0)
    }

    fn set_active(env: &Env, count: u32) {
        env.storage()
            .instance()
            .set(&symbol_short!("active"), &count);
    }

    /// Returns the last reported status for a subscription, or `None`.
    pub fn get_status(env: Env, subscription_id: u64) -> Option<u32> {
        env.storage()
            .instance()
            .get::<_, u32>(&Self::status_key(subscription_id))
    }

    /// Returns the last reported total charged for a subscription, or `None`.
    pub fn get_total_charged(env: Env, subscription_id: u64) -> Option<i128> {
        env.storage()
            .instance()
            .get::<_, i128>(&Self::charged_key(subscription_id))
    }

    /// Returns the current `active_subscriptions` counter.
    pub fn get_active_subscriptions(env: Env) -> u32 {
        Self::active(&env)
    }

    pub fn register_subscription(
        env: Env,
        subscription_id: u64,
        _subscriber: Address,
        _merchant: Address,
        _token: Address,
    ) -> Result<(), Error> {
        // The real registry requires the subscription contract's auth;
        // satisfy that expectation so mock_all_auths covers it.
        if Self::is_armed(&env) {
            return Err(Error::RegistryUpdateFailed);
        }
        // A freshly registered subscription is active: STATUS_ACTIVE == 0.
        env.storage()
            .instance()
            .set(&Self::status_key(subscription_id), &0u32);
        env.storage()
            .instance()
            .set(&Self::charged_key(subscription_id), &0i128);
        Self::set_active(&env, Self::active(&env).saturating_add(1));
        Ok(())
    }

    pub fn update_subscription(
        env: Env,
        subscription_id: u64,
        total_charged: i128,
        status: u32,
    ) -> Result<(), Error> {
        if Self::is_armed(&env) {
            return Err(Error::RegistryUpdateFailed);
        }
        let previous = Self::get_status(env.clone(), subscription_id);
        env.storage()
            .instance()
            .set(&Self::status_key(subscription_id), &status);
        env.storage()
            .instance()
            .set(&Self::charged_key(subscription_id), &total_charged);

        // Keep the active counter in sync with status transitions, the way
        // the real registry's MerchantStats do.
        let was_active = previous == Some(registry::STATUS_ACTIVE);
        let is_active = status == registry::STATUS_ACTIVE;
        let active = Self::active(&env);
        if was_active && !is_active {
            Self::set_active(&env, active.saturating_sub(1));
        } else if !was_active && is_active {
            Self::set_active(&env, active.saturating_add(1));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use soroban_sdk::testutils::{Address as _, Events as _};

    use super::super::setup::{Setup, AMOUNT, CAP, INTERVAL};
    use super::{MockRegistry, MockRegistryClient};
    use crate::events::Cancelled;
    use crate::{Error, SubStatus};

    struct Linked {
        s: super::super::setup::Setup,
        index: MockRegistryClient<'static>,
    }

    fn linked() -> Linked {
        let s = Setup::new();
        let index = MockRegistryClient::new(&s.env, &s.env.register(MockRegistry, ()));
        s.client.set_registry(&s.admin, &index.address);
        Linked { s, index }
    }

    #[test]
    fn lifecycle_calls_are_mirrored_with_registry_status_codes() {
        let l = linked();
        let id = l.s.subscribe();
        assert_eq!(l.index.get_status(&id), Some(registry::STATUS_ACTIVE));
        assert_eq!(l.index.get_active_subscriptions(), 1);

        l.s.client.pause(&l.s.subscriber, &id);
        assert_eq!(l.index.get_status(&id), Some(registry::STATUS_PAUSED));
        assert_eq!(l.index.get_active_subscriptions(), 0);

        l.s.client.resume(&l.s.subscriber, &id);
        assert_eq!(l.index.get_status(&id), Some(registry::STATUS_ACTIVE));
        assert_eq!(l.index.get_active_subscriptions(), 1);

        l.s.client.charge(&l.s.merchant, &id);
        assert_eq!(l.index.get_total_charged(&id), Some(AMOUNT));

        l.s.client.cancel(&l.s.subscriber, &id);
        assert_eq!(l.index.get_status(&id), Some(registry::STATUS_CANCELLED));
        assert_eq!(l.index.get_active_subscriptions(), 0);
    }

    #[test]
    fn a_refusing_registry_never_blocks_a_cancel() {
        let l = linked();
        let id = l.s.subscribe();
        l.index.arm();

        l.s.client.cancel(&l.s.subscriber, &id);

        assert_eq!(l.s.sub(id).status, SubStatus::Cancelled);
        assert_eq!(
            l.s.env
                .events()
                .all()
                .filter_by_contract(&l.s.client.address),
            [Cancelled {
                subscription_id: id,
                subscriber: l.s.subscriber.clone(),
                total_charged: 0,
                unused_cap: CAP,
                allowance_updated: true,
                registry_updated: false,
            }
            .to_xdr(&l.s.env, &l.s.client.address)]
        );
    }

    #[test]
    fn an_armed_registry_blocks_subscribe_instead_of_losing_the_record() {
        let l = linked();
        l.index.arm();
        let result = l.s.client.try_subscribe(
            &l.s.subscriber,
            &l.s.merchant,
            &l.s.token.address,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &0,
            &0,
        );
        assert!(matches!(result, Err(Ok(Error::RegistryUpdateFailed))));
        assert_eq!(l.s.client.get_subscription_count(), 0);
    }
}
