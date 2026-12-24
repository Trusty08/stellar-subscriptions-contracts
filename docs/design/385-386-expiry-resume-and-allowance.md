# Design note: expiry interaction with `resume` and token allowance (#385, #386)

Status: proposed — documents current behavior with regression tests and opens
design questions for maintainer sign-off before changing contract semantics.

## #385 — `resume` after `expires_at`

### Current behavior

`resume` inspects only `sub.status` (`Paused` → `Active`) and does not check
`sub.expires_at`. A paused subscription whose `expires_at` ledger has passed
can therefore be resumed back to `Active` with `next_charge_ledger` set to
`now`. Subsequent calls to `is_chargeable` still return `false`, and `charge`
still rejects with `Error::SubscriptionExpired` without mutating state.

This is covered by
`resuming_an_expired_subscription_succeeds_but_charge_still_fails` in
`contracts/subscription/src/test/expiry.rs`.

It matches [`52b-subscribe-until.md`](52b-subscribe-until.md), which chose not
to make expiry a `SubStatus` variant and enforced it only in `charge` (and
chargeability views).

### Options for maintainer decision

1. **Keep current behavior (status quo).**
   - Pros: keeps `pause`/`resume` purely lifecycle-status operations; no new
     error path on `resume`; `charge` still enforces `SubscriptionExpired`.
   - Cons: confusing UX — a subscriber can "resume" a subscription that can
     never be charged again, leaving it `Active` in storage and the registry.
2. **Reject `resume` when `sub.expires_at != 0 && now > sub.expires_at`.**
   - Pros: fails fast with `Error::SubscriptionExpired` and prevents a dead
     subscription from returning to `Active` (and being reported as resumed to
     the registry).
   - Cons: slightly inconsistent unless other non-final transitions (such as
     `pause` and `lower_cap`) are also reviewed for expiry checks; note that
     `cancel` must remain allowed so subscribers can reclaim allowance and
     finalize the record.

### Open question

Should `resume` return `Error::SubscriptionExpired` once
`sub.expires_at != 0 && now > sub.expires_at`? If so, should `pause` and
`lower_cap` stay as-is or adopt the same check?

## #386 — expired subscriptions in `allowance::outstanding`

### Current behavior

`allowance::outstanding` skips only final statuses (`Cancelled`, `Exhausted`,
`MerchantEnded`). An expired subscription whose status is still `Active` or
`Paused` continues to count its remaining cap toward the token allowance until
the subscriber explicitly cancels it.

This is covered by
`refresh_allowance_still_counts_an_expired_subscription_until_cancelled` in
`contracts/subscription/src/test/allowance.rs`.

### Why `outstanding` does not currently filter by `expires_at`

1. **Simulation-vs-submission drift safety.** `outstanding` runs inside
   `allowance::sync`, which executes a nested token `approve` signed by the
   subscriber during `subscribe`, `cancel`, `lower_cap`, and
   `refresh_allowance`. As documented in
   [`../allowance-model.md`](../allowance-model.md) and `CONTRIBUTING.md`,
   arguments to signed nested calls must not depend on the exact current
   ledger. If `outstanding` excluded subscriptions when
   `env.ledger().sequence() > sub.expires_at`, a transaction simulated at
   `expires_at` and landed at `expires_at + 1` would sign the higher allowance
   and trap on-chain with an auth mismatch.
2. **Expiry is not a `SubStatus` variant.** Consistent with
   [`52b-subscribe-until.md`](52b-subscribe-until.md), only terminal status
   transitions drop a subscription from `outstanding`.
3. **Defence in depth, not enforcement.** `charge` enforces `expires_at`
   before any transfer, so an expired subscription's remaining cap cannot be
   charged even while it remains approved. CAP, INTERVAL, and REVOCATION are
   unaffected.
4. **Explicit reclaim path already exists.** Calling `cancel` on an expired
   subscription moves it to `Cancelled` (a final status) and synchronously
   recomputes the allowance without that subscription's remaining cap, with no
   dependence on the current ledger.

### Alternative

Exclude expired subscriptions inside `outstanding` anyway (accepting a rare
auth mismatch if a subscriber submits an allowance-syncing transaction right
across a subscription's exact `expires_at` ledger boundary), or introduce an
explicit state transition that marks expired subscriptions final before
excluding them from `outstanding`.

### Open question

Keep `outstanding` free of `env.ledger().sequence()` checks (relying on
`cancel` to release expired caps), or accept boundary-ledger simulation drift
and exclude expired subscriptions directly?
