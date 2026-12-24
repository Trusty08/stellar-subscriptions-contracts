//! Issue #387: Table-driven test matrix for every state transition.
//!
//! Five statuses × four entry points = 20 cells. Each cell either succeeds
//! or returns an exact error. The table documents every legal and illegal
//! transition so accidental changes in the match arms are caught immediately.

use super::setup::{expect_err, Setup, AMOUNT, INTERVAL, CAP};
use crate::{Error, SubStatus};

// ── helpers ──────────────────────────────────────────────────────────────────

fn reach_paused(s: &Setup) -> u64 {
    let id = s.subscribe();
    s.client.pause(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Paused);
    id
}

fn reach_cancelled(s: &Setup) -> u64 {
    let id = s.subscribe();
    s.client.cancel(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Cancelled);
    id
}

fn reach_exhausted(s: &Setup) -> u64 {
    // A subscription with cap == one period is exhausted by one charge.
    let id = s.subscribe_with(AMOUNT, INTERVAL, AMOUNT);
    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::Exhausted);
    id
}

fn reach_merchant_ended(s: &Setup) -> u64 {
    let id = s.subscribe();
    s.client.merchant_end(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::MerchantEnded);
    id
}

// ── cancel ───────────────────────────────────────────────────────────────────

#[test]
fn cancel_from_active_succeeds() {
    let s = Setup::new();
    let id = s.subscribe();
    s.client.cancel(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Cancelled);
}

#[test]
fn cancel_from_paused_succeeds() {
    let s = Setup::new();
    let id = reach_paused(&s);
    s.client.cancel(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Cancelled);
}

#[test]
fn cancel_from_cancelled_is_rejected() {
    let s = Setup::new();
    let id = reach_cancelled(&s);
    expect_err(
        s.client.try_cancel(&s.subscriber, &id),
        Error::SubscriptionCancelled,
    );
}

#[test]
fn cancel_from_exhausted_is_rejected() {
    let s = Setup::new();
    let id = reach_exhausted(&s);
    expect_err(
        s.client.try_cancel(&s.subscriber, &id),
        Error::SubscriptionExhausted,
    );
}

#[test]
fn cancel_from_merchant_ended_succeeds() {
    // Subscriber may cancel a merchant-ended subscription to clean up the
    // allowance.
    let s = Setup::new();
    let id = reach_merchant_ended(&s);
    s.client.cancel(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Cancelled);
}

// ── pause ─────────────────────────────────────────────────────────────────────

#[test]
fn pause_from_active_succeeds() {
    let s = Setup::new();
    let id = s.subscribe();
    s.client.pause(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Paused);
}

#[test]
fn pause_from_paused_is_rejected() {
    let s = Setup::new();
    let id = reach_paused(&s);
    expect_err(
        s.client.try_pause(&s.subscriber, &id),
        Error::AlreadyPaused,
    );
}

#[test]
fn pause_from_cancelled_is_rejected() {
    let s = Setup::new();
    let id = reach_cancelled(&s);
    expect_err(
        s.client.try_pause(&s.subscriber, &id),
        Error::SubscriptionCancelled,
    );
}

#[test]
fn pause_from_exhausted_is_rejected() {
    let s = Setup::new();
    let id = reach_exhausted(&s);
    expect_err(
        s.client.try_pause(&s.subscriber, &id),
        Error::SubscriptionExhausted,
    );
}

#[test]
fn pause_from_merchant_ended_is_rejected() {
    let s = Setup::new();
    let id = reach_merchant_ended(&s);
    expect_err(
        s.client.try_pause(&s.subscriber, &id),
        Error::SubscriptionMerchantEnded,
    );
}

// ── resume ───────────────────────────────────────────────────────────────────

#[test]
fn resume_from_active_is_rejected() {
    let s = Setup::new();
    let id = s.subscribe();
    expect_err(
        s.client.try_resume(&s.subscriber, &id),
        Error::NotPaused,
    );
}

#[test]
fn resume_from_paused_succeeds() {
    let s = Setup::new();
    let id = reach_paused(&s);
    s.client.resume(&s.subscriber, &id);
    assert_eq!(s.sub(id).status, SubStatus::Active);
}

#[test]
fn resume_from_cancelled_is_rejected() {
    let s = Setup::new();
    let id = reach_cancelled(&s);
    expect_err(
        s.client.try_resume(&s.subscriber, &id),
        Error::SubscriptionCancelled,
    );
}

#[test]
fn resume_from_exhausted_is_rejected() {
    let s = Setup::new();
    let id = reach_exhausted(&s);
    expect_err(
        s.client.try_resume(&s.subscriber, &id),
        Error::SubscriptionExhausted,
    );
}

#[test]
fn resume_from_merchant_ended_is_rejected() {
    let s = Setup::new();
    let id = reach_merchant_ended(&s);
    expect_err(
        s.client.try_resume(&s.subscriber, &id),
        Error::SubscriptionMerchantEnded,
    );
}

// ── merchant_end ─────────────────────────────────────────────────────────────

#[test]
fn merchant_end_from_active_succeeds() {
    let s = Setup::new();
    let id = s.subscribe();
    s.client.merchant_end(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::MerchantEnded);
}

#[test]
fn merchant_end_from_paused_succeeds() {
    let s = Setup::new();
    let id = reach_paused(&s);
    s.client.merchant_end(&s.merchant, &id);
    assert_eq!(s.sub(id).status, SubStatus::MerchantEnded);
}

#[test]
fn merchant_end_from_cancelled_is_rejected() {
    let s = Setup::new();
    let id = reach_cancelled(&s);
    expect_err(
        s.client.try_merchant_end(&s.merchant, &id),
        Error::SubscriptionCancelled,
    );
}

#[test]
fn merchant_end_from_exhausted_is_rejected() {
    let s = Setup::new();
    let id = reach_exhausted(&s);
    expect_err(
        s.client.try_merchant_end(&s.merchant, &id),
        Error::SubscriptionExhausted,
    );
}

#[test]
fn merchant_end_from_merchant_ended_is_rejected() {
    let s = Setup::new();
    let id = reach_merchant_ended(&s);
    expect_err(
        s.client.try_merchant_end(&s.merchant, &id),
        Error::SubscriptionMerchantEnded,
    );
}
