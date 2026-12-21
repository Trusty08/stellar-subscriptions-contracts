//! Paged and counted merchant listings.

use soroban_sdk::{testutils::Address as _, Address};

use super::setup::{expect_err, Setup};
use crate::Error;

#[test]
fn merchant_pages_are_contiguous_and_capped_at_the_limit() {
    let s = Setup::new();
    for _ in 0..5 {
        s.subscribe();
    }
    let full = s.client.get_by_merchant(&s.merchant);
    let first = s.client.get_by_merchant_page(&s.merchant, &0, &2);
    let second = s.client.get_by_merchant_page(&s.merchant, &2, &2);
    let last = s.client.get_by_merchant_page(&s.merchant, &4, &2);
    let past_end = s.client.get_by_merchant_page(&s.merchant, &5, &2);

    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 2);
    assert_eq!(last.len(), 1);
    assert!(past_end.is_empty());

    // The pages run end to end, with no gaps and no repeats.
    assert_eq!(first.get(0).unwrap().id, full.get(0).unwrap().id);
    assert_eq!(first.get(1).unwrap().id, second.get(0).unwrap().id);
    assert_eq!(second.get(1).unwrap().id, last.get(0).unwrap().id);
    assert_eq!(last.get(0).unwrap().id, full.get(4).unwrap().id);

    // A limit above MAX_PAGE_SIZE is rejected, not silently truncated.
    expect_err(
        s.client
            .try_get_by_merchant_page(&s.merchant, &0, &(crate::MAX_PAGE_SIZE + 1)),
        Error::PageTooLarge,
    );
}

#[test]
fn merchant_page_limit_boundary_is_enforced() {
    let s = Setup::new();
    for _ in 0..5 {
        s.subscribe();
    }

    // A limit exactly at the maximum is accepted.
    let at_max = s
        .client
        .get_by_merchant_page(&s.merchant, &0, &crate::MAX_PAGE_SIZE);
    assert_eq!(at_max.len(), 5);

    // A limit one past the maximum is rejected with PageTooLarge.
    expect_err(
        s.client
            .try_get_by_merchant_page(&s.merchant, &0, &(crate::MAX_PAGE_SIZE + 1)),
        Error::PageTooLarge,
    );
}

#[test]
fn merchant_page_with_zero_limit_returns_empty() {
    let s = Setup::new();
    for _ in 0..3 {
        s.subscribe();
    }
    // A zero limit is a valid request that yields no entries, regardless of offset.
    assert!(s.client.get_by_merchant_page(&s.merchant, &0, &0).is_empty());
    assert!(s.client.get_by_merchant_page(&s.merchant, &1, &0).is_empty());
    assert!(s.client.get_by_merchant_page(&s.merchant, &3, &0).is_empty());
}

#[test]
fn counts_match_the_listings_and_a_party_with_none_counts_zero() {
    let s = Setup::new();
    let stranger = Address::generate(&s.env);
    assert_eq!(s.client.count_by_merchant(&stranger), 0);
    assert_eq!(s.client.count_by_subscriber(&stranger), 0);

    for _ in 0..3 {
        s.subscribe();
    }
    assert_eq!(
        s.client.count_by_merchant(&s.merchant),
        s.client.get_by_merchant(&s.merchant).len()
    );
    assert_eq!(s.client.count_by_merchant(&s.merchant), 3);
    assert_eq!(s.client.count_by_subscriber(&s.subscriber), 3);
}
