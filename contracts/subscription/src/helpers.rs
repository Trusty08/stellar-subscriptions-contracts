//! Internal helpers of `SubscriptionContract`.
//!
//! The helpers themselves live in the private `impl SubscriptionContract`
//! block at the bottom of `lib.rs`, next to the entry points that call
//! them, so the contract's status-reporting logic (`report`, which mirrors
//! totals and status into the linked registry) stays in one place.
