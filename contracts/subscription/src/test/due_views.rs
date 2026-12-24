//! due_for_merchant: which of a merchant's subscriptions are due, with paging
//! and the per-call scan cap.

extern crate std;

use soroban_sdk::{testutils::Address as _, Address, Vec};

use super::setup::{Setup, AMOUNT, CAP, INTERVAL};
use crate::MAX_SCAN;

fn ids(list: Vec<u64>) -> std::vec::Vec<u64> {
    list.iter().collect()
}

fn subscribe_for(s: &Setup, merchant: &Address) -> u64 {
    s.client.subscribe(
        &s.subscriber,
        merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &0,
    )
}

/// Subscribe as `subscriber`, so many subscriptions can be created for one
/// merchant without hitting the per-subscriber, per-token open cap.
fn subscribe_as(s: &Setup, subscriber: &Address, merchant: &Address) -> u64 {
    s.client.subscribe(
        subscriber,
        merchant,
        &s.token.address,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &0,
        &0,
    )
}

#[test]
fn due_lists_only_chargeable_subscriptions_of_this_merchant() {
    let s = Setup::new();
    let a = s.subscribe();
    let b = s.subscribe();
    let c = s.subscribe();
    let other = Address::generate(&s.env);
    let other_id = subscribe_for(&s, &other);

    // `a` has just been charged, so it waits out its interval.
    s.client.charge(&s.merchant, &a);
    let (due, next) = s.client.due_for_merchant(&s.merchant, &0, &10);
    assert_eq!(ids(due), std::vec![b, c]);
    assert_eq!(next, None);
    // The other merchant's subscription is never considered.
    let (due, next) = s.client.due_for_merchant(&other, &0, &10);
    assert_eq!(ids(due), std::vec![other_id]);
    assert_eq!(next, None);
}

#[test]
fn cancelled_subscriptions_are_never_due() {
    let s = Setup::new();
    let a = s.subscribe();
    let b = s.subscribe();
    s.client.cancel(&s.subscriber, &a);

    let (due, next) = s.client.due_for_merchant(&s.merchant, &0, &10);
    assert_eq!(ids(due), std::vec![b]);
    assert_eq!(next, None);
}

#[test]
fn paging_resumes_from_the_returned_position_until_the_index_ends() {
    let s = Setup::new();
    let a = s.subscribe();
    let b = s.subscribe();
    let c = s.subscribe();
    s.client.charge(&s.merchant, &a);

    let (first, cursor) = s.client.due_for_merchant(&s.merchant, &0, &1);
    assert_eq!(ids(first), std::vec![b]);
    let cursor = cursor.expect("more of the index remains");

    let (second, cursor) = s.client.due_for_merchant(&s.merchant, &cursor, &1);
    assert_eq!(ids(second), std::vec![c]);
    assert_eq!(cursor, None);
}

#[test]
fn a_call_reads_at_most_max_scan_entries_and_resumes_after_them() {
    let s = Setup::new();
    // Rotate subscribers so no single one hits the per-token open-subscription
    // cap while filling the merchant's index beyond MAX_SCAN.
    let subscribers: std::vec::Vec<Address> = (0..3)
        .map(|_| Address::generate(&s.env))
        .collect();
    for subscriber in &subscribers {
        s.mint(subscriber, 1_000_000);
    }
    let mut owned: std::vec::Vec<(u64, Address)> = std::vec::Vec::new();
    for index in 0..(MAX_SCAN + 5) {
        let subscriber = &subscribers[index as usize % subscribers.len()];
        owned.push((subscribe_as(&s, subscriber, &s.merchant), subscriber.clone()));
    }
    let ids_in_index: std::vec::Vec<u64> = owned.iter().map(|(id, _)| *id).collect();

    // Cancel the first MAX_SCAN, so the first call scans them and finds none due.
    for (id, subscriber) in &owned[..MAX_SCAN as usize] {
        s.client.cancel(subscriber, id);
    }

    let (due, cursor) = s.client.due_for_merchant(&s.merchant, &0, &50);
    assert!(due.is_empty());
    assert_eq!(cursor, Some(MAX_SCAN));

    let (due, cursor) = s.client.due_for_merchant(&s.merchant, &MAX_SCAN, &50);
    assert_eq!(ids(due), ids_in_index[MAX_SCAN as usize..].to_vec());
    assert_eq!(cursor, None);
}
