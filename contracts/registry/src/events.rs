//! Events emitted when the registry's index changes, so off-chain indexers
//! can follow the registry without polling its storage.
//!
//! Each event's first topic is its snake_case name, followed by the
//! subscription id. Events are published only after a write succeeds.

// `contractevent` emits undocumentable topic/publish machinery alongside
// each struct below; an `#[allow(missing_docs)]` on just the struct doesn't
// cover those siblings, since they're new top-level items the macro emits
// next to it, not descendants of it. A module-level `allow` (this file is
// its own module) covers everything emitted lexically inside it.
#![allow(missing_docs)]

use soroban_sdk::{contractevent, Address};

/// The admin linked the subscription and plan contracts allowed to write.
/// Emitted once, by `set_writers`, with both linked addresses.
#[allow(missing_docs)]
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WritersSet {
    #[topic]
    pub subscription_contract: Address,
    #[topic]
    pub plan_contract: Address,
}

/// A subscription was indexed for the first time. Starts Active.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubscriptionRegistered {
    /// Id of the subscription that was indexed.
    #[topic]
    pub subscription_id: u64,
    /// Subscriber who owns the subscription.
    #[topic]
    pub subscriber: Address,
    /// Merchant whose plan the subscription is against.
    #[topic]
    pub merchant: Address,
    /// The token the subscription is charged in, so indexers learn it from
    /// the event instead of reading the record (issue #399).
    pub token: Address,
}

/// A subscription's indexed total and status changed.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubscriptionUpdated {
    /// Id of the subscription that was updated.
    #[topic]
    pub subscription_id: u64,
    /// Cumulative amount charged against the subscription so far.
    pub total_charged: i128,
    /// The subscription's new status (one of the `STATUS_*` constants).
    pub status: u32,
}
