//! The registry's stats are kept up to date incrementally. After any sequence
//! of valid registrations and updates they must equal a fold over every
//! record, recomputed from scratch — globally and per merchant (issue #401).

extern crate std;

use proptest::prelude::*;
use soroban_sdk::{testutils::Address as _, Address, Env};

use crate::{
    MerchantStats, RegistryContract, RegistryContractClient, SubscriptionRecord, STATUS_ACTIVE,
    STATUS_MERCHANT_ENDED,
};

#[derive(Clone, Debug)]
enum Op {
    /// Register the next subscription under `merchant % MERCHANTS`.
    Register { merchant: u64 },
    /// Update the subscription at `target % count` to a larger total with a
    /// status code. Refused updates (for example after a final status, or a
    /// no-op report) are ignored, so only accepted ones reach the stats.
    Update {
        target: u64,
        delta: i128,
        status: u32,
    },
}

/// Distinct merchants the property drives at once, so per-merchant counters
/// are folded per merchant rather than one global bucket.
const MERCHANTS: usize = 3;

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        2 => any::<u64>().prop_map(|merchant| Op::Register { merchant }),
        3 => (any::<u64>(), 0i128..500, 0u32..(STATUS_MERCHANT_ENDED + 1)).prop_map(
            |(target, delta, status)| Op::Update { target, delta, status }
        ),
    ]
}

/// Every stored record, read through the public API.
fn records(client: &RegistryContractClient) -> std::vec::Vec<SubscriptionRecord> {
    client
        .get_all_subscriptions()
        .iter()
        .map(|id| client.get_subscription_record(&id))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn stats_always_equal_a_fold_over_the_records(ops in prop::collection::vec(op(), 1..60)) {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let subs = Address::generate(&env);
        let plans = Address::generate(&env);
        let subscriber = Address::generate(&env);
        let merchants: std::vec::Vec<Address> = (0..MERCHANTS)
            .map(|_| Address::generate(&env))
            .collect();
        let token = Address::generate(&env);
        let client = RegistryContractClient::new(&env, &env.register(RegistryContract, ()));
        client.initialize(&admin);
        client.set_writers(&admin, &subs, &plans);

        for op in ops {
            match op {
                Op::Register { merchant } => {
                    let id = client.get_all_subscriptions().len() as u64 + 1;
                    let merchant = merchants[(merchant as usize) % MERCHANTS].clone();
                    client.register_subscription(&id, &subscriber, &merchant, &token);
                }
                Op::Update { target, delta, status } => {
                    let count = client.get_all_subscriptions().len() as u64;
                    if count == 0 {
                        continue;
                    }
                    let id = target % count + 1;
                    let current = client.get_subscription_record(&id).total_charged;
                    let _ = client.try_update_subscription(&id, &(current + delta), &status);
                }
            }

            let stored = records(&client);
            let stats = client.get_stats();
            prop_assert_eq!(stats.total_subscriptions, stored.len() as u64);
            prop_assert_eq!(
                stats.active_subscriptions,
                stored.iter().filter(|r| r.status == STATUS_ACTIVE).count() as u64
            );
            prop_assert_eq!(
                stats.total_charged_volume,
                stored.iter().map(|r| r.total_charged).sum::<i128>()
            );

            // Per-merchant counters must equal the same fold restricted to
            // that merchant's records, including merchants never registered.
            for merchant in &merchants {
                let owned: std::vec::Vec<&SubscriptionRecord> =
                    stored.iter().filter(|r| r.merchant == *merchant).collect();
                let folded = MerchantStats {
                    subscriptions: owned.len() as u64,
                    active_subscriptions: owned
                        .iter()
                        .filter(|r| r.status == STATUS_ACTIVE)
                        .count() as u64,
                    total_charged_volume: owned.iter().map(|r| r.total_charged).sum::<i128>(),
                };
                prop_assert_eq!(client.get_merchant_stats(merchant), folded);
            }
        }
    }
}
