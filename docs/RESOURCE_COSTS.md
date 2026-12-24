# Per-entry-point resource costs

**This document is a structural analysis, not a measurement.** It was
written against commit `90ac93c05507f0eb9a7f600b47b7da46c1937b6a` of this
repository without running any build or test tooling, by reading every
state-changing entry point's body and counting its real storage
reads/writes, event emissions, and any loop whose length scales with a
caller-supplied collection (a batch, a page, or an account's history).

It exists to tell a human **where to look** for the operations likely to
dominate an entry point's real instruction/ledger-entry cost before they run
a real measurement — it does not substitute for one. To get real numbers,
run `env.cost_estimate().budget()` / `.resources()` inside a test, the same
way `contracts/subscription/tests/instruction_cost.rs` already measures the
cost of walking a subscriber's full history at 10, 100 and 1,000
subscriptions (`cargo test -p subscription --test instruction_cost --
--nocapture`). Any specific instruction count, ledger-entry count, or fee
estimate in this file would be fabricated and must not be trusted; none is
given here.

## How to read this table

- **Storage ops**: a rough count of distinct `.get()` / `.set()` /
  `.remove()`-style storage calls in the function's own body, not counting
  calls made inside a cross-contract invocation it triggers (those are
  listed separately under "Cross-contract calls").
- **Scales with**: if present, the real loop variable or collection whose
  length the function's cost grows with. "—" means the function's own cost
  is independent of caller input (fixed-shape storage access only).
- **Cross-contract calls**: a real call this entry point makes into another
  contract in this workspace, which has its own real storage cost on the
  other side not counted in this row.

## `contracts/plan/src/lib.rs`

| Function | Storage ops | Scales with | Cross-contract calls | Events |
|---|---|---|---|---|
| `initialize` | 1 write (admin) | — | — | — |
| `set_registry` | 1 write (registry link) | — | — | — |
| `create_plan` | 1 write (new `Plan`) + 3 index pushes (`ByMerchant`, `AllPlans`, `ByToken`) | — | `registry.register_plan` (only if a registry is linked) | `PlanCreated` |
| `set_plan_description` | delegates to `update_plan_description` | — | — | — |
| `update_plan_description` | 1 read + 1 write (`Plan`) | — | — | `PlanDescriptionUpdated` |
| `increment_subscriber_count` | 1 read + 1 write (`Plan`) | — | — | — |
| `deactivate_plan` | 1 read + 1 write (`Plan`) | — | — | `PlanDeactivated` |
| `reactivate_plan` | 1 read + 1 write (`Plan`) | — | — | `PlanReactivated` |

## `contracts/registry/src/lib.rs`

| Function | Storage ops | Scales with | Cross-contract calls | Events |
|---|---|---|---|---|
| `initialize` | 1 write (admin) | — | — | — |
| `set_writers` | 1 read (admin) + 1 write (`Writers`) | — | — | — |
| `register_plan` | 1 read (writers, for auth) + 1 write (plan mark) + 1 read + 1 write (`RegistryStats`) | — | — | — |
| `register_subscription` | 1 read (writers) + 1 write (`SubscriptionRecord`) + 3 index pushes (`all ids`, `by status`, `by merchant`) + read/write `RegistryStats` + read/write `MerchantStats` | — | — | `SubscriptionRegistered` |
| `update_subscription` | 1 read (writers) + 1 read + 1 write (`SubscriptionRecord`) + read/write `RegistryStats` + read/write `MerchantStats` (conditional active-count adjustment if status changed) | — | — | `SubscriptionUpdated` |
| `keep_alive` | 1 instance-TTL bump + a real loop over every tracked subscription id to extend each one's TTL — **writes no data**, only extends lifetime | the registry's total tracked-subscription count | — | — |

`keep_alive`'s cost is the one genuinely unbounded-by-design entry point in
this table: it is permissionless and its real cost scales with however many
subscriptions the registry has ever tracked, which is why it is documented
as intended for an operator's periodic cron job rather than a
per-transaction call a user triggers.

## `contracts/subscription/src/lib.rs`

| Function | Storage ops | Scales with | Cross-contract calls | Events |
|---|---|---|---|---|
| `initialize` | 1 write (admin) | — | — | — |
| `set_plan_contract` | 1 read + 1 write (link) | — | — | — |
| `set_registry` | 1 read + 1 write (link) | — | — | — |
| `subscribe` / `subscribe_simple` / `subscribe_until` (all three route through `subscribe_inner`) | 1 write (new `Subscription`) + index pushes (`BySubscriber`, `ByMerchant`, `ByPlan` if `plan_id != 0`) + open-subscription-count check before writing | **the subscriber's full subscription history**, via `allowance::sync`'s `outstanding()` walk (same unbounded walk `SECURITY.md`'s "Known limits" section documents for `cancel`/`refresh_allowance`) | `plan.check_plan` (read-only) if `plan_id != 0`; `registry.register_subscription` if a registry is linked; token `approve` via `allowance::sync` | `Subscribed` |
| `charge` | 1 read + 1 write (`Subscription`) + 2 index-TTL touches (`BySubscriber`, `ByMerchant`) + conditional index removal if the charge exhausts the cap | — (single subscription; no loop) | token `transfer_from`; `registry.update_subscription` via `report` | `Charged` |
| `batch_charge` | — (delegates per-id to `charge`) | **`ids.len()`**, up to `MAX_BATCH` — real cost is `charge`'s own cost times the batch size, all-or-nothing (one failure rolls back the whole transaction) | same as `charge`, once per id | `Charged` once per id |
| `batch_charge_soft` | — (delegates per-id to `charge`) | **`ids.len()`**, up to `MAX_BATCH` — same per-id cost as `batch_charge`, but failures are collected instead of aborting the batch | same as `charge`, once per id (even for ids that ultimately fail) | `Charged` for each id that succeeds |
| `cancel` | 1 read + 1 write (`Subscription`) + conditional plan-index removal | **the subscriber's full history**, via `allowance::sync` (same unbounded walk as `subscribe`) | token `approve` via `allowance::sync` (best-effort — failure does not block cancellation); `registry.update_subscription` via `report` (best-effort) | `Cancelled` |
| `cancel_all` | — (delegates per-id to `cancel`) | **the subscriber's full `BySubscriber` index**, filtered to the given `token` — every non-final id in that token is individually cancelled, each paying `cancel`'s own real cost (including its own `allowance::sync` walk) | same as `cancel`, once per matching id | `Cancelled` once per matching id |
| `pause` | 1 read + 1 write (`Subscription`) | — | `registry.update_subscription` via `report` | `Paused` |
| `resume` | 1 read + 1 write (`Subscription`) | — | `registry.update_subscription` via `report` | `Resumed` |
| `lower_cap` | 1 read + 1 write (`Subscription`) | the subscriber's full history, via `allowance::sync` | token `approve` via `allowance::sync`; `registry.update_subscription` via `report` | `CapLowered` |
| `associate_plan` | 1 read + 1 write (`Subscription`) + 1 index push (`ByPlan`) | — | `plan.check_plan` (read-only); `plan.increment_subscriber_count` if this is the first association (see `SECURITY.md`'s note on that function's own missing auth check) | `PlanAssociated` |
| `merchant_end` | 1 read + 1 write (`Subscription`) + conditional plan-index removal | — | `registry.update_subscription` via `report` (best-effort) | `MerchantEnded` |
| `refresh_allowance` | — (delegates to `allowance::sync`) | **the subscriber's full history** (same unbounded walk) | token `approve` | — |

The repeated "scales with the subscriber's full history" note above is the
same real, already-documented limitation in `SECURITY.md`'s "Known limits
and what is not proven" section (`allowance::sync` / `outstanding()` has no
cap, unlike `get_by_subscriber`, which refuses more than `MAX_LIST_SIZE`).
This document does not add a new finding there — it is cross-referencing the
same real limit from every real entry point that triggers it, so an
integrator budgeting gas for `subscribe`, `cancel`, `lower_cap`, or
`refresh_allowance` for a subscriber with an unusually large history knows
to look at the existing `instruction_cost.rs` benchmark's real numbers for
that specific cost, not this document's qualitative read/write counts.
