# Subscription contract

`contracts/subscription` — recurring, capped, revocable pull payments.

A subscriber authorizes a merchant **once**: a fixed amount per billing
interval, up to a total cap. The merchant then pulls each period's charge
without needing the subscriber again. The subscriber can pause, resume or
cancel at any time.

## The three invariants

Everything else in this contract exists to serve these. Each is enforced in
`charge()` before any funds move, and each has dedicated tests.

| Invariant | Enforcing function | Unit tests | Fuzz coverage | Live check |
|---|---|---|---|---|
| **CAP** | [`charge()`](../contracts/subscription/src/lib.rs): checked `total_charged + amount_per_period` against `total_cap` | [`invariant_cap.rs`](../contracts/subscription/src/test/invariant_cap.rs), especially `cap_rejects_charge_that_would_exceed_total_cap` | `invariants_hold_for_any_sequence_of_actions` in [`fuzz.rs`](../contracts/subscription/src/test/fuzz.rs) | `CAP` case in [`verify-testnet.sh`](../scripts/verify-testnet.sh) |
| **INTERVAL** | [`charge()`](../contracts/subscription/src/lib.rs): compare with `next_charge_ledger`, then schedule from the actual charge ledger | [`invariant_interval.rs`](../contracts/subscription/src/test/invariant_interval.rs), especially `interval_rejects_second_charge_in_the_same_ledger` and `interval_late_charge_does_not_unlock_catch_up_charges` | `invariants_hold_for_any_sequence_of_actions` in [`fuzz.rs`](../contracts/subscription/src/test/fuzz.rs) | `INTERVAL` cases in [`verify-testnet.sh`](../scripts/verify-testnet.sh) |
| **REVOCATION** | [`charge()`](../contracts/subscription/src/lib.rs): only `Active` is chargeable; [`cancel()`](../contracts/subscription/src/lib.rs) writes final `Cancelled` status | [`invariant_revocation.rs`](../contracts/subscription/src/test/invariant_revocation.rs), especially `revocation_charge_after_cancel_is_rejected` and `revocation_is_permanent` | `invariants_hold_for_any_sequence_of_actions` in [`fuzz.rs`](../contracts/subscription/src/test/fuzz.rs) | `REVOCATION` cases in [`verify-testnet.sh`](../scripts/verify-testnet.sh) |

The fuzz test drives random sequences of charge / pause / resume / cancel with
random time gaps and asserts all three after every step. Run the live checks
after a demo Testnet deployment with `make verify`.

## Lifecycle

```mermaid
stateDiagram-v2
    [*] --> Active: subscribe (subscriber)
    Active --> Active: charge (merchant)
    Active --> Paused: pause (subscriber)
    Paused --> Active: resume (subscriber)
    Active --> Cancelled: cancel (subscriber)
    Paused --> Cancelled: cancel (subscriber)
    MerchantEnded --> Cancelled: cancel (subscriber)
    Active --> MerchantEnded: merchant_end (merchant)
    Paused --> MerchantEnded: merchant_end (merchant)
    Active --> Exhausted: charge reaching total_cap
    Cancelled --> [*]
    Exhausted --> [*]
    MerchantEnded --> [*]
```

`Cancelled`, `Exhausted`, and `MerchantEnded` are final states; a subscription
in any of them can never be charged again. Status discriminants are part of the
interface (`Active = 0`, `Paused = 1`, `Cancelled = 2`, `Exhausted = 3`,
`MerchantEnded = 4`) and are never renumbered.

## Who may call what

| Function | Signature required | Notes |
|---|---|---|
| `initialize(admin)` | admin | Once. |
| `set_plan_contract(admin, plan_contract)` | admin | Once, before the first subscription. |
| `set_registry(admin, registry)` | admin | Once, before the first subscription. |
| `subscribe_simple(subscriber, merchant, token, amount_per_period, interval_ledgers, total_cap, plan_id) -> u64` | **subscriber** | Convenience wrapper around `subscribe` with `trial_ledgers = 0`. Same errors as `subscribe`. |
| `subscribe(subscriber, merchant, token, amount_per_period, interval_ledgers, total_cap, plan_id, trial_ledgers) -> u64` | **subscriber** | Grants consent and approves the token allowance. Fails with `TooManySubscriptions` if the subscriber already holds `MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN` open subscriptions in `token`. |
| `subscribe_until(subscriber, merchant, token, amount_per_period, interval_ledgers, total_cap, plan_id, expires_at) -> u64` | **subscriber** | As `subscribe`, but the subscription expires at ledger `expires_at`. Rejects `expires_at <= current ledger` with `InvalidExpiry` before consuming an id. |
| `charge(merchant, subscription_id)` | **merchant** | Must be the subscription's merchant. See [`charge()` in detail](#charge-in-detail). |
| `batch_charge(merchant, ids)` | **merchant** (via `charge`, once per id) | Charges every id in order through the full `charge` checks; the first failure aborts the whole call and rolls back every prior charge in the batch. `BatchTooLarge` if `ids.len() > MAX_BATCH`; `DuplicateSubscriptionId` if `ids` repeats an id, checked up front before any charge. |
| `batch_charge_soft(merchant, ids) -> Vec<Result<(), Error>>` | **merchant** (via `charge`, once per id) | Like `batch_charge`, but charges as many as possible: a failed id's error is recorded at its position in the returned vector instead of aborting the others. A batch that is too large or has a duplicate id returns a single-element vector (`Err(BatchTooLarge)` / `Err(DuplicateSubscriptionId)`) and charges nothing. |
| `cancel(subscriber, subscription_id)` | **subscriber** | Final. Allowed from Active, Paused or MerchantEnded. Can never be blocked by the token or registry. |
| `cancel_all(subscriber, token) -> Vec<u64>` | **subscriber** | Cancels every one of the subscriber's non-final subscriptions in `token`; final ones are skipped, not errored. Returns the ids actually cancelled. |
| `pause(subscriber, subscription_id)` | **subscriber** | Only an Active subscription can be paused (`AlreadyPaused` otherwise). |
| `resume(subscriber, subscription_id)` | **subscriber** | Only a Paused subscription can be resumed (`NotPaused` otherwise). |
| `lower_cap(subscriber, subscription_id, new_cap)` | **subscriber** | Only decreases are allowed (`CapNotLowered` otherwise) and never below `total_charged` (`InvalidCap`). Fails on a final subscription. Re-syncs the token allowance and reports to the registry. |
| `associate_plan(subscriber, subscription_id, plan_id)` | **subscriber** | Retroactively links an ad-hoc subscription (`plan_id == 0`) to an existing plan whose terms already match exactly (`check_plan`). `plan_id == 0` fails with `PlanNotFound`. Bumps the plan's subscriber count on first association. |
| `merchant_end(merchant, subscription_id)` | **merchant** | Final. Mirrors `cancel`, initiated by the merchant. Allowed from Active or Paused. |
| `refresh_allowance(subscriber, token) -> i128` | **subscriber** | Re-approves the outstanding cap with a fresh expiry. |
| `charges_remaining(subscription_id) -> i128`, `next_charge_in(subscription_id) -> u32` | none | Views. Whole periods the cap still allows, and ledgers until a charge may succeed (0 if due now). Both return 0 for final subscriptions (Cancelled, Exhausted, MerchantEnded). |
| `get_allowance_status(subscriber, token) -> (i128, i128)` | none | View: `(outstanding_cap, current_allowance)`. The allowance expiry is not readable through the token interface. |
| `get_subscription(subscription_id)`, `get_subscription_by_id(subscription_id)` | none | Views. `get_subscription_by_id` is an alias of `get_subscription`. |
| `get_subscription_summary(subscription_id) -> SubscriptionSummary` | none | View. See [`get_subscription_summary`](#get_subscription_summary) below. |
| `is_chargeable(subscription_id) -> bool`, `remaining_cap(subscription_id) -> i128`, `charge_status(subscription_id) -> ChargeStatus` | none | Views. See [Charge status](#charge-status) for `charge_status`. |
| `get_by_subscriber(subscriber) -> Vec<Subscription>`, `get_by_merchant(merchant) -> Vec<Subscription>` | none | Views, oldest first. `ListTooLarge` if that party's index holds more than `MAX_LIST_SIZE` (200) subscriptions — see [List size limit](#list-size-limit). |
| `get_by_subscriber_page(subscriber, offset, limit) -> Vec<Subscription>`, `get_by_merchant_page(merchant, offset, limit) -> Vec<Subscription>` | none | Paginated variants of the above. See [Pagination](#pagination). |
| `count_open_by_token(subscriber, token) -> u32` | none | View. Count of the subscriber's non-final subscriptions in `token` — the same count `subscribe`'s `TooManySubscriptions` check is against. |
| `get_subscription_count() -> u64` | none | View. Total number of subscriptions ever created (final or not). |
| `count_by_subscriber(subscriber) -> u32`, `count_by_merchant(merchant) -> u32` | none | Views. Counts without loading the full `Subscription` list. |
| `due_for_merchant(merchant, start, limit) -> (Vec<u64>, Option<u32>)` | none | View. Ids of the merchant's subscriptions that `is_chargeable` reports due, scanning at most `MAX_SCAN` index entries per call; resume from the returned position until it is `None`. `limit` is clamped to `MAX_PAGE_LIMIT`. |
| `get_by_plan(plan_id) -> Vec<Subscription>`, `get_by_plan_page(plan_id, offset, limit) -> Vec<Subscription>`, `count_by_plan(plan_id) -> u32` | none | Views over the `ByPlan` index — see [Plans](#plans). `get_by_plan_page`'s `limit` is capped at `MAX_PAGE_SIZE`. |
| `get_plan_contract() -> Option<Address>`, `get_registry() -> Option<Address>`, `get_admin() -> Address` | none | Views. |

### `get_subscription_summary`

For callers who only need a subscription's status and running totals (e.g.
analytics dashboards), `get_subscription_summary(id) -> SubscriptionSummary`
returns a lightweight struct instead of the full `Subscription`:

```text
SubscriptionSummary {
    id: u64,
    status: SubStatus,
    total_charged: i128,
    next_charge_ledger: u32,
}
```

This avoids the instruction cost of loading and returning fields (token,
amounts, ledgers, plan id) the caller does not need.

### List size limit

`get_by_subscriber` and `get_by_merchant` return `Error::ListTooLarge` if
that party's index holds more than `MAX_LIST_SIZE` (200) subscriptions,
instead of attempting to load and return an unbounded list. See
`SECURITY.md` for the full resource-exhaustion discussion.
| `get_subscription_by_id`, `is_chargeable`, `remaining_cap`, `get_by_subscriber`, `get_by_merchant`, `get_by_plan`, `get_by_plan_page`, `count_by_plan`, `get_plan_contract`, `get_registry` | none | Views. |
| `get_subscription`, `is_chargeable`, `remaining_cap`, `get_by_subscriber`, `get_by_merchant`, `get_by_plan`, `get_by_plan_page`, `count_by_plan`, `get_plan_contract`, `get_registry` | none | Views. `get_by_plan_page(plan_id, offset, limit)` is capped at `MAX_PAGE_SIZE`. |

The admin **cannot** charge, cancel, pause or resume anything, and cannot
change a link once set.

## `charge()` in detail

Checks run in this order; the first failure returns its error and nothing
changes:

1. `merchant.require_auth()`
2. Load the subscription → `SubscriptionNotFound`
3. Status is `Active` → `SubscriptionPaused` / `SubscriptionCancelled` /
   `SubscriptionExhausted` / `SubscriptionMerchantEnded` (checked **before**
   confirming the caller is this subscription's merchant, deliberately: an
   unrelated caller who is not the merchant must not be able to learn a
   subscription's status by comparing a `NotMerchant` response against a
   status error on a different call)
4. Caller is the subscription's merchant → `NotMerchant`
5. `now <= expires_at` → `SubscriptionExpired` (see [Expiry](#expiry); the
   boundary is inclusive, matching the "allowed at exactly `expires_at`" rule
   below)
6. `now >= next_charge_ledger` → `IntervalNotElapsed`
7. `total_charged.checked_add(amount_per_period)` → `Overflow`
8. New total `<= total_cap` → `CapExceeded`

### Which error wins

Because every check above runs sequentially and `charge` returns on the
first failure, only **one** error ever comes back even when several
conditions would independently fail. The order matters for what a merchant
can and cannot infer from it:

- A **status** failure (`SubscriptionPaused` / `SubscriptionCancelled` /
  `SubscriptionExhausted` / `SubscriptionMerchantEnded`) is reported even to
  a caller who is not the subscription's merchant — status is checked first,
  before merchant identity, by design (see above).
- `NotMerchant` means the subscription is real, `Active`, and simply belongs
  to a different merchant; it is never returned for a subscription in a
  terminal or paused state, since status would have failed first.
- `SubscriptionExpired` and `IntervalNotElapsed` are both "not due yet"
  conditions, but if a subscription is both expired and its interval has not
  elapsed, `SubscriptionExpired` wins (checked first) — this is the case a
  trial pushing `next_charge_ledger` past `expires_at` produces; see
  [Expiry and trials](#expiry-and-trials).
- `CapExceeded` only ever appears once status, merchant, expiry and interval
  have all already passed — reaching it means the charge would otherwise
  have succeeded.
- `TransferFailed` is the last possible failure: every contract-side
  invariant already held, and only the token itself refused the transfer.

Then state is written (`total_charged`, `last_charge_ledger`,
`next_charge_ledger = now + interval_ledgers`, and `Exhausted` if the cap is
reached exactly), the token pulls `amount_per_period` subscriber → merchant
with `transfer_from`, and the registry (if linked) is updated. A refused
transfer returns `TransferFailed`; returning an error rolls back the state
write, so a failed pull never counts against the cap or the schedule.

Because the next charge is scheduled from the ledger the charge actually
happened, a merchant who charges late cannot then fire several charges in a
row to "catch up".

A cap that is not a whole number of periods is allowed: with `amount = 100`
and `cap = 250`, two charges succeed and the third is rejected with
`CapExceeded`. The subscription stays `Active` with 50 unchargeable.

## Expiry

A subscription may carry an `expires_at` ledger. It is **inclusive**: a charge
is allowed at exactly `expires_at` and rejected from `expires_at + 1` onward.
`is_chargeable` follows the same rule, so the two never disagree.

Once the expiry has passed, `charge` returns `SubscriptionExpired` and
`is_chargeable` returns `false`; nothing else about the subscription changes.

### Expiry and trials

A trial (`trial_ledgers`) delays the first charge by pushing
`next_charge_ledger` forward at `subscribe`. The trial and the expiry are
independent, and the contract does not adjust one for the other. If the trial
extends **past** `expires_at`, there is no ledger at which the first charge is
both due and unexpired:

- `is_chargeable` returns `false`;
- `charge` returns `SubscriptionExpired` (the expiry check runs before the
  interval check, so the error is `SubscriptionExpired`, not
  `IntervalNotElapsed`).

The subscription is not broken — it simply never becomes chargeable. A
subscriber who wants a trial must choose `expires_at` at least
`trial_ledgers` beyond the current ledger, or the merchant must charge before
the trial ends (which the interval check forbids). If the trial ends **before**
`expires_at`, the first charge works normally and later charges fail with
`SubscriptionExpired` once the expiry passes.

## Charge status

`charge_status(subscription_id)` reports what a `charge` call would do right
now, without changing state:

| Status | Meaning |
|---|---|
| `Chargeable` | A charge would succeed. |
| `TooEarly` | `now < next_charge_ledger` (`IntervalNotElapsed`). |
| `Paused` | Status is `Paused` (`SubscriptionPaused`). |
| `Cancelled` | Status is `Cancelled` (`SubscriptionCancelled`). |
| `Exhausted` | Status is `Exhausted` (`SubscriptionExhausted`). |
| `CapWouldBeExceeded` | The next charge would exceed `total_cap` (`CapExceeded`). |
| `Expired` | `now > expires_at` (`SubscriptionExpired`). |
| `MerchantEnded` | The merchant has ended the subscription (`SubscriptionMerchantEnded`). |

The statuses are checked in the same order as `charge()`, so the reported
status always matches the error a `charge` call would return. `subscribe` and
`subscribe_simple` set `expires_at` to `0` (no expiry); `subscribe_until`
takes it as an argument and rejects `expires_at <= current ledger` with
`InvalidExpiry`. See [Expiry](#expiry) above for the exact boundary and how
it interacts with trials.

## Pause and resume

Pausing blocks charges and changes nothing else. Resuming sets
`next_charge_ledger = max(next_charge_ledger, now)`:

- resumed before the next charge was due → the original schedule is kept;
- resumed after it fell due → exactly one charge is available immediately.

Paused periods are never billed, and pausing can never pull a charge earlier.

## Token allowance

A Soroban token `transfer` requires the payer's signature at call time, which
a pull payment cannot have. So `subscribe` makes the subscriber approve this
contract as a spender, and `charge` uses `transfer_from`.

The allowance is kept equal to the sum of cap still chargeable across the
subscriber's non-final subscriptions **in that token**. It is recomputed from
contract state on `subscribe`, `cancel` and `refresh_allowance`, so a second
subscription adds to the allowance instead of overwriting the first, and
cancelling releases only that subscription's share.

The allowance is defence in depth, not the enforcement: the three invariants
are enforced by the contract's own checks and hold regardless of the
allowance.

Allowances expire. The contract approves until the network's maximum entry
lifetime, measured from the start of the current ~1-day window of 17,280
ledgers. A subscription that outlives that must have `refresh_allowance`
called by its subscriber, or charges will fail with `TransferFailed` — which
changes no state, so nothing is lost.

The window alignment matters for wallets. A subscriber signs the nested
`approve` with exactly the arguments seen during simulation, and the
transaction lands a few ledgers later. If the expiry were computed from the
exact current ledger it would differ by then, the signature would not match,
and `subscribe` would pass simulation but fail on-chain (this happened on
Testnet before the fix). With alignment the expiry only changes when a window
boundary falls between simulation and submission; that rare call fails
cleanly with `ApprovalFailed` and can simply be retried.
`test/simulation_drift.rs` covers `subscribe`, `cancel` and
`refresh_allowance` signed several ledgers before they land.

## Plans

`plan_id = 0` is an ad-hoc subscription. A non-zero `plan_id` requires a
linked plan contract (`PlanContractNotSet`), an existing plan
(`PlanNotFound`) that is still active (`PlanInactive`), and exactly the plan's
merchant, token, amount and interval (`PlanMismatch`). The subscriber still
chooses their own `total_cap`.

The plan is checked only at `subscribe`. Deactivating a plan afterwards has no
effect on existing subscriptions — what the subscriber authorized governs.

Subscriptions created from a plan are indexed under `DataKey::ByPlan(plan_id)`.
The index lists **only non-final plan subscriptions** — those whose status is
`Active` or `Paused`. When a subscription becomes final it is removed from the
index: `cancel` removes it, and so do exhaustion in `charge` and
`merchant_end`. Callers that need the full history (including cancelled,
exhausted and merchant-ended subscriptions) should read the events or the
registry instead.

The index is readable through:

- `get_by_plan(plan_id)` returns every non-final subscription for the plan;
- `get_by_plan_page(plan_id, offset, limit)` returns a page of them;
- `count_by_plan(plan_id)` returns the number of non-final subscriptions for
  the plan.

Ad-hoc subscriptions (`plan_id = 0`) are **not** indexed and never appear in
these views.

## Registry

If a registry is linked, `subscribe` registers the subscription and `charge`,
`pause`, `resume` and `cancel` report its new total and status. A failed
registry call fails `subscribe`, `charge`, `pause` and `resume` (rolling them
back) so the index never silently drifts. `cancel` is the exception: it always
succeeds and reports the outcome in the event's `registry_updated` flag.

## Events

| Event | Topics | Data |
|---|---|---|
| `plan_contract_linked` | admin, plan_contract | — |
| `registry_linked` | admin, registry | — |
| `subscribed` | subscription_id, subscriber, merchant | token, amount_per_period, interval_ledgers, total_cap, plan_id, trial_ledgers, expires_at |
| `charged` | subscription_id, merchant | token, amount, total_charged, next_charge_ledger, exhausted |
| `cancelled` | subscription_id, subscriber | token, amount_per_period, total_charged, unused_cap, allowance_updated, registry_updated |
| `merchant_ended` | subscription_id, merchant | token, amount_per_period, total_charged, registry_updated |
| `cancelled` | subscription_id, subscriber | ledger, total_charged, unused_cap, allowance_updated, registry_updated |
| `paused` | subscription_id, subscriber | ledger |
| `resumed` | subscription_id, subscriber | next_charge_ledger |
| `allowance_refreshed` | subscriber, token | amount |
| `plan_associated` | subscription_id, subscriber | plan_id |
| `merchant_ended` | subscription_id, merchant | ledger, total_charged |
| `cap_lowered` | subscription_id, subscriber | old_cap, new_cap |

A rejected call emits nothing. Every state-change event (`paused`,
`cancelled`, `merchant_ended`) carries the ledger it took effect in as its
first data field, named `ledger`; schedule points such as
`next_charge_ledger` or `expires_at` keep their own names. See
[events.md](events.md) for the full field-by-field reference.
| `cap_lowered` | subscription_id, subscriber | old_cap, new_cap |
| `plan_associated` | subscription_id, subscriber | plan_id |
| `allowance_refreshed` | subscriber, token | amount |

A rejected call emits nothing.

## Errors

| Code | Name | Meaning |
|---|---|---|
| 1 | `AlreadyInitialized` | |
| 2 | `NotInitialized` | |
| 3 | `Unauthorized` | Caller is not the admin. |
| 4 | `InvalidAmount` | `amount_per_period <= 0`. |
| 5 | `InvalidInterval` | `interval_ledgers == 0`. |
| 6 | `InvalidCap` | `total_cap < amount_per_period`. |
| 7 | `SameParty` | Subscriber and merchant are the same address. |
| 8 | `SubscriptionNotFound` | |
| 9 | `NotMerchant` | `charge` caller is not the subscription's merchant. |
| 10 | `NotSubscriber` | Subscriber-only action by someone else. |
| 11 | `IntervalNotElapsed` | **INTERVAL** rejection. |
| 12 | `CapExceeded` | **CAP** rejection. |
| 13 | `Overflow` | Checked arithmetic overflowed. |
| 14 | `SubscriptionCancelled` | **REVOCATION** rejection. |
| 15 | `SubscriptionPaused` | |
| 16 | `SubscriptionExhausted` | |
| 17 | `AlreadyPaused` | |
| 18 | `NotPaused` | |
| 19 | `TransferFailed` | Token refused the pull (balance or allowance). No state changed. |
| 20 | `ApprovalFailed` | Token refused the allowance. |
| 21 | `PlanNotFound` | |
| 22 | `PlanInactive` | |
| 23 | `PlanMismatch` | Terms differ from the plan's. |
| 24 | `AlreadyConfigured` | A link was already set, or a subscription already exists. |
| 25 | `PlanContractNotSet` | Non-zero `plan_id` with no plan contract linked. |
| 26 | `RegistryUpdateFailed` | |
| 27 | `BatchTooLarge` | A batch operation exceeded its maximum size. |
| 28 | `SubscriptionMerchantEnded` | The merchant ended the subscription. |
| 29 | `ListTooLarge` | A list view would return more than `MAX_LIST_SIZE` entries. |
| 30 | `SubscriptionExpired` | `now > expires_at`. No state changed. |
| 31 | `InvalidExpiry` | `expires_at <= current ledger` in `subscribe_until`. |
| 32 | `CapNotLowered` | `lower_cap` was given a cap that is not strictly below the current one. |
| 33 | `TooManySubscriptions` | **CAP** — the subscriber already holds `MAX_OPEN_SUBSCRIPTIONS_PER_TOKEN` open subscriptions in this token. |
| 34 | `PageTooLarge` | `limit > MAX_PAGE_SIZE` in a page view. |
| 35 | `DuplicateSubscriptionId` | `batch_charge` / `batch_charge_soft` received the same `subscription_id` more than once. |

Codes are append-only. (Codes 32–35 were previously assigned to all four of these variants at once — a duplicate-discriminant bug in `errors.rs`, fixed alongside this doc; no test compared by numeric code, only by variant, so the fix changes no observable behavior.)

## Trust assumptions and limits

- **Admin** can only link contracts, once, before the first subscription. It
  cannot touch any subscription.
- **Linked registry** can affect liveness — a broken registry makes
  `subscribe`, `charge`, `pause` and `resume` fail — but never safety. It can
  never make a charge succeed that the invariants reject, and it can never
  block `cancel`.
- **Token** is chosen by the subscriber and merchant. A misbehaving token can
  make charges fail, but cannot make the contract record a charge that did not
  transfer.
- `get_by_subscriber` / `get_by_merchant` and the allowance recomputation
  iterate over every subscription that party has ever had. Parties with very
  large numbers of subscriptions should be served by an off-chain indexer
  reading the events.

## Pagination

The paginated views (`get_by_subscriber_page`, `get_by_merchant_page`,
`get_by_plan_page`) take an `offset: u32` and a `limit: u32`. A `limit` of `0`
is valid and means "no entries": the view returns an empty vector rather than
an error. This policy is applied consistently across every paginated view, so
callers can always treat `limit = 0` as a cheap way to probe a view without
fetching data. A non-zero `limit` returns at most that many entries, starting
at `offset`.

Every page view enforces `MAX_PAGE_SIZE` (100): a `limit` larger than
`MAX_PAGE_SIZE` is rejected with `Error::PageTooLarge` rather than being
clamped, so a caller can never request more entries than a transaction can
read.
