//! Interval bounds: any non-zero interval is accepted at subscribe time, and
//! the largest representable one still schedules a charge without overflow.

use super::setup::{Setup, AMOUNT, CAP, START_LEDGER};

#[test]
fn the_largest_representable_interval_is_accepted_and_chargeable() {
    let s = Setup::new();
    // `now + u32::MAX` would overflow, so the contract cannot pre-compute the
    // trial-delayed first charge for it; anything else is accepted as-is and
    // CAP/INTERVAL remain enforced by `charge` itself.
    let id = s.subscribe_with(AMOUNT, u32::MAX - START_LEDGER, CAP);
    assert_eq!(s.sub(id).interval_ledgers, u32::MAX - START_LEDGER);

    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).next_charge_ledger, u32::MAX);
}

#[test]
fn an_interval_that_fits_at_the_current_ledger_can_be_charged() {
    let s = Setup::new();
    // The largest interval that still fits: now + interval == u32::MAX.
    let interval = u32::MAX - START_LEDGER;
    let id = s.subscribe_with(AMOUNT, interval, CAP);

    s.client.charge(&s.merchant, &id);
    assert_eq!(s.sub(id).next_charge_ledger, u32::MAX);
}
