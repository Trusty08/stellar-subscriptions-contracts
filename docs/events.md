# Events reference

All state changes in the Stellar Subscriptions contracts are recorded as
Soroban contract events. This document lists every event, its topics (in
order), its data fields and types, when it is emitted, and one decoded
example taken from Testnet.

> **Ledger convention.** Every event that records a state change carries the
> ledger sequence it took effect in as its first data field, named `ledger`:
> `paused`, `cancelled` and `merchant_ended` all do, so consumers can read
> "when" from event data uniformly. Ledger values that are schedule points,
> not state changes (`next_charge_ledger`, `expires_at`, `trial_ledgers`,
> `created_at`), keep their own names and positions.

> **Keeping this in sync.** Every event struct is defined in source code
> (listed in the *Source* column). When adding a new event or changing a
> field, update this document in the same PR. The PR checklist in
> [CONTRIBUTING.md](../CONTRIBUTING.md) includes this step.

---

## Subscription contract

Source: `contracts/subscription/src/events.rs`

### `subscribed`

Emitted when a subscriber creates a new subscription.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"subscribed"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| topic 3 | merchant | `Address` | merchant's Stellar address |
| data 0 | token | `Address` | token contract address |
| data 1 | amount_per_period | `i128` | e.g. `10000000` |
| data 2 | interval_ledgers | `u32` | e.g. `720` |
| data 3 | total_cap | `i128` | e.g. `120000000` |
| data 4 | plan_id | `u64` | `0` for ad-hoc, non-zero for plan-based |
| data 5 | trial_ledgers | `u32` | number of ledgers in the trial period, e.g. `0` for no trial |
| data 6 | expires_at | `u32` | ledger sequence at which the subscription expires |

**When emitted:** at the end of a successful `subscribe()` call, after the
token allowance is approved and the registry is updated.

**Decoded example (Testnet, subscription 1):**

```json
{
  "type": "contract",
  "ledger": 4692992,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "subscribed",
    1,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4",
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": [
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
    10000000,
    720,
    120000000,
    1,
    0,
    4693712
  ]
}
```

---

### `charged`

Emitted when a merchant successfully pulls one period's payment.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"charged"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | merchant | `Address` | merchant's Stellar address |
| data 0 | token | `Address` | the subscription's token contract address |
| data 1 | amount | `i128` | amount transferred this charge |
| data 2 | total_charged | `i128` | cumulative total charged so far |
| data 3 | next_charge_ledger | `u32` | earliest ledger the next charge may land |
| data 4 | exhausted | `bool` | `true` if this charge reached `total_cap` |

**When emitted:** after state is written and the token transfer succeeds.
A failed charge emits nothing.

**Decoded example (Testnet, charge on subscription 1):**

```json
{
  "type": "contract",
  "ledger": 4692994,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "charged",
    1,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": [
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
    10000000,
    10000000,
    4693714,
    false
  ]
}
```

---

### `cancelled`

Emitted when a subscriber cancels. Cancellation is final; no further events
will be emitted for this subscription.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"cancelled"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| data 0 | token | `Address` | the subscription's token contract address |
| data 1 | amount_per_period | `i128` | charge amount per billing interval |
| data 2 | total_charged | `i128` | total charged before cancellation |
| data 3 | unused_cap | `i128` | cap that was authorized but never charged |
| data 4 | allowance_updated | `bool` | whether the token allowance was cleaned up |
| data 5 | registry_updated | `bool` | whether the registry recorded the cancellation |
| data 0 | ledger | `u32` | ledger sequence at which the cancellation took effect |
| data 1 | total_charged | `i128` | total charged before cancellation |
| data 2 | unused_cap | `i128` | cap that was authorized but never charged |
| data 3 | allowance_updated | `bool` | whether the token allowance was cleaned up |
| data 4 | registry_updated | `bool` | whether the registry recorded the cancellation |

**When emitted:** at the end of `cancel()`, after state is written.
`allowance_updated` and `registry_updated` may be `false` if the
corresponding follow-up call failed; the cancellation itself is always
effective.

**Decoded example (Testnet):**

```json
{
  "type": "contract",
  "ledger": 4693010,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "cancelled",
    4,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4"
  ],
  "data": [
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCNIM",
    10000000,
    4693010,
    10000000,
    110000000,
    true,
    true
  ]
}
```

---

### `paused`

Emitted when a subscriber pauses charging.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"paused"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| data 0 | ledger | `u32` | ledger sequence at which the pause took effect |

**When emitted:** at the end of a successful `pause()` call.

**Decoded example (Testnet):**

```json
{
  "type": "contract",
  "ledger": 4693001,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "paused",
    4,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4"
  ],
  "data": [4693001]
}
```

---

### `merchant_ended`

Emitted when a merchant ends a subscription. Ending is final; no further
charges, pauses, resumes, or subscriber cancellations can change the
subscription.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"merchant_ended"` |
| topic 1 | subscription_id | `u64` | the ended subscription's id |
| topic 2 | merchant | `Address` | merchant who ended the subscription |
| data 0 | token | `Address` | the subscription's token contract address |
| data 1 | amount_per_period | `i128` | charge amount per billing interval |
| data 2 | total_charged | `i128` | cumulative amount charged before the subscription ended |
| data 3 | registry_updated | `bool` | whether the registry recorded the end |
| data 0 | ledger | `u32` | ledger sequence at which the subscription ended |
| data 1 | total_charged | `i128` | cumulative amount charged before the subscription ended |

**When emitted:** at the end of a successful `merchant_end()` call, after state
is written and the registry follow-up is attempted. `registry_updated` may be
`false` if the registry call failed; the end itself is always effective.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4694201,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "merchant_ended",
    4,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": [
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCNIM",
    10000000,
    30000000,
    true
  ]
  "data": [4694201, 30000000]
}
```

---

### `resumed`

Emitted when a subscriber resumes charging after a pause.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"resumed"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| data 0 | next_charge_ledger | `u32` | earliest ledger the next charge may land |

**When emitted:** at the end of a successful `resume()` call.

**Decoded example (Testnet):**

```json
{
  "type": "contract",
  "ledger": 4693005,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "resumed",
    4,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4"
  ],
  "data": [4693001]
}
```

---

### `plan_associated`

Emitted when a subscriber retroactively links an ad-hoc subscription to a
plan.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_associated"` |
| topic 1 | subscription_id | `u64` | the associated subscription's id |
| topic 2 | subscriber | `Address` | subscriber who associated the subscription |
| data 0 | plan_id | `u64` | id of the plan being associated |

**When emitted:** at the end of a successful `associate_plan()` call.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4694202,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "plan_associated",
    4,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4"
  ],
  "data": [1]
}
```

---

### `allowance_refreshed`

Emitted when a subscriber re-approves the contract's spending allowance with
a fresh expiry.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"allowance_refreshed"` |
| topic 1 | subscriber | `Address` | subscriber's Stellar address |
| topic 2 | token | `Address` | token contract address |
| data 0 | amount | `i128` | new allowance amount approved |

**Note:** unlike the other subscription events, this event is keyed by
`subscriber` + `token`, not by `subscription_id`, because the allowance is
shared across all of a subscriber's active subscriptions in that token.

**When emitted:** at the end of a successful `refresh_allowance()` call.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4694200,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "allowance_refreshed",
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4",
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC"
  ],
  "data": [110000000]
}
```

---

### `plan_contract_linked`

Emitted when the admin links the plan contract that plan ids are checked
against. Linking is one-time and only allowed before the first subscription,
so an indexer that sees this event knows exactly which plan contract the
subscription contract trusts.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_contract_linked"` |
| topic 1 | admin | `Address` | admin who performed the link |
| topic 2 | plan_contract | `Address` | the linked plan contract address |

No data fields.

**When emitted:** at the end of a successful `set_plan_contract()` call. A
rejected link emits nothing.

---

### `registry_linked` (subscription contract)

Emitted when the admin links the registry that lifecycle changes are reported
to. One-time, before the first subscription.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"registry_linked"` |
| topic 1 | admin | `Address` | admin who performed the link |
| topic 2 | registry | `Address` | the linked registry contract address |

No data fields.

**When emitted:** at the end of a successful `set_registry()` call. A rejected
link emits nothing.
### `cap_lowered`

Emitted when a subscriber lowers a subscription's total cap.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"cap_lowered"` |
| topic 1 | subscription_id | `u64` | the subscription's id |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| data 0 | old_cap | `i128` | cap before the change |
| data 1 | new_cap | `i128` | cap after the change |

**When emitted:** at the end of a successful `lower_cap()` call, after the
allowance is re-synced and the registry is updated.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4694300,
  "contractId": "CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM",
  "topics": [
    "cap_lowered",
    4,
    "GBKAVFZ5GCZMMIV3ZKZL5USKFYT5DBBZTY4P5V5J75ANHWTX7GASETK4"
  ],
  "data": [120000000, 60000000]
}
```

---

## Plan contract

Source: `contracts/plan/src/lib.rs`

### `plan_created`

Emitted when a merchant publishes a new billing plan.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_created"` |
| topic 1 | plan_id | `u64` | e.g. `1` |
| topic 2 | merchant | `Address` | merchant's Stellar address |
| data 0 | name | `String` | plan display name (1–64 bytes) |
| data 1 | token | `Address` | token contract address |
| data 2 | amount_per_period | `i128` | e.g. `10000000` |
| data 3 | interval_ledgers | `u32` | e.g. `720` |
| data 4 | default_cap | `i128` | suggested cap (>= amount_per_period) |
| data 5 | created_at | `u32` | ledger sequence at which the plan was created |
| data 6 | description | `Option<String>` | description (0–256 bytes), `null` if unset |

**When emitted:** at the end of a successful `create_plan()` call, after the
plan is registered with the registry.

**Decoded example (Testnet, Plan 1 "Demo hourly"):**

```json
{
  "type": "contract",
  "ledger": 4692990,
  "contractId": "CDKFRKPA2EIYMW2GX2FY4ZFQ2VAFS5UZD5BHAZLCIGRA7N24N2DFAYN3",
  "topics": [
    "plan_created",
    1,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": [
    "Demo hourly",
    "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
    10000000,
    720,
    120000000,
    4692990,
    "Hourly demo plan for testing"
  ]
}
```

---

### `plan_description_updated`

Emitted when a merchant updates the description of an existing plan.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_description_updated"` |
| topic 1 | plan_id | `u64` | e.g. `1` |
| topic 2 | merchant | `Address` | merchant's Stellar address |
| data 0 | description | `Option<String>` | new description (0–256 bytes), `null` if cleared |

**When emitted:** at the end of a successful `update_plan_description()`
call (or its deprecated alias, `set_plan_description()`), after the plan is
updated in storage.

**Decoded example (Testnet, Plan 1):**

```json
{
  "type": "contract",
  "ledger": 4695100,
  "contractId": "CDKFRKPA2EIYMW2GX2FY4ZFQ2VAFS5UZD5BHAZLCIGRA7N24N2DFAYN3",
  "topics": [
    "plan_description_updated",
    1,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": [
    "Updated hourly demo plan"
  ]
}
```

---

### `plan_deactivated`

Emitted when a merchant deactivates a plan. A deactivated plan cannot accept
new subscriptions until it is reactivated with `reactivate_plan()`.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_deactivated"` |
| topic 1 | plan_id | `u64` | e.g. `1` |
| topic 2 | merchant | `Address` | merchant's Stellar address |

No data fields.

**When emitted:** at the end of a successful `deactivate_plan()` call.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4695000,
  "contractId": "CDKFRKPA2EIYMW2GX2FY4ZFQ2VAFS5UZD5BHAZLCIGRA7N24N2DFAYN3",
  "topics": [
    "plan_deactivated",
    1,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": []
}
```

---

### `plan_reactivated`

Emitted when a merchant reactivates a previously deactivated plan. The plan
keeps its original `plan_id` and can accept new subscriptions again.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"plan_reactivated"` |
| topic 1 | plan_id | `u64` | e.g. `1` |
| topic 2 | merchant | `Address` | merchant's Stellar address |

No data fields.

**When emitted:** at the end of a successful `reactivate_plan()` call.

**Decoded example:**

```json
{
  "type": "contract",
  "ledger": 4695100,
  "contractId": "CDKFRKPA2EIYMW2GX2FY4ZFQ2VAFS5UZD5BHAZLCIGRA7N24N2DFAYN3",
  "topics": [
    "plan_reactivated",
    1,
    "GCLAL5UFF47MT7JMJHSS4BWXMMKJSTGYE62HJ5X77N45UKLF7BIDKKTU"
  ],
  "data": []
}
```

---

### `registry_linked` (plan contract)

Emitted when the admin links the registry that every new plan is counted in.
Linking is one-time and only allowed before the first plan.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"registry_linked"` |
| topic 1 | admin | `Address` | admin who performed the link |
| topic 2 | registry | `Address` | the linked registry contract address |

No data fields.

**When emitted:** at the end of a successful `set_registry()` call. A rejected
link emits nothing.

---

## Registry contract

Source: `contracts/registry/src/events.rs`

The registry emits one event per successful index write. A rejected call emits
nothing. Indexers can follow these instead of polling `get_stats`.

### `writers_set`

Emitted when the admin links the subscription and plan contracts allowed to
write to the registry. Linking is one-time, so this event records exactly
which contracts the registry trusted from that point on.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"writers_set"` |
| topic 1 | subscription_contract | `Address` | the linked subscription contract address |
| topic 2 | plan_contract | `Address` | the linked plan contract address |

No data fields.

**When emitted:** at the end of a successful `set_writers()` call. A rejected
link emits nothing.

### `subscription_registered`

Emitted by `register_subscription` when a subscription is indexed for the first
time. It starts Active.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"subscription_registered"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| topic 2 | subscriber | `Address` | subscriber's Stellar address |
| topic 3 | merchant | `Address` | merchant's Stellar address |
| data 0 | token | `Address` | the token the subscription is charged in |

### `subscription_updated`

Emitted by `update_subscription` after the indexed total and status change.

| Position | Kind | Type | Value |
|---|---|---|---|
| topic 0 | event name | `Symbol` | `"subscription_updated"` |
| topic 1 | subscription_id | `u64` | e.g. `1` |
| data 0 | total_charged | `i128` | new total, raw token units |
| data 1 | status | `u32` | new status: 0 Active, 1 Paused, 2 Cancelled, 3 Exhausted, 4 MerchantEnded |

The registry's own state can still be reconstructed from the subscription
contract's events; these events are a convenience for indexers that only watch
the registry.

---

## Querying events

To fetch events from the Testnet deployment using the Stellar CLI:

```bash
stellar events \
  --network testnet \
  --contract-id CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM \
  --start-ledger 4692990
```

To filter to a specific event type (e.g., only `charged` events):

```bash
stellar events \
  --network testnet \
  --contract-id CAW5H4BH5VXWR23DFUVMY45TL7JSMTDZTH3E7LMMXW5LZ7FMDL33KXMM \
  --start-ledger 4692990 \
  --topic1 charged
```

See [DEPLOYMENTS.md](../DEPLOYMENTS.md) for all contract ids.
