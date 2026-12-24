# Reading a failed transaction

When a Soroban transaction fails you will see either a **simulation error**
(before anything is sent) or an **on-chain failure** (after the transaction
lands). This guide shows you how to find the root cause in both cases and map
it back to a contract error code.

## Simulation errors vs on-chain failures

| Kind | When it appears | What it means |
|---|---|---|
| **Simulation error** | Before broadcast, during fee estimation | The node ran the contract locally and it reverted. Nothing was sent; no fee was charged. |
| **On-chain failure** | After the transaction is included in a ledger | The transaction landed but the contract reverted. The fee *is* charged; the sequence number advances. |

Both expose the same error structure. The difference is only timing.

---

## Finding the error code

### Using the Stellar CLI

```bash
# Simulate a charge that fires too early (INTERVAL not elapsed)
stellar contract invoke \
  --id <SUBSCRIPTION_CONTRACT_ID> \
  --network testnet \
  --source merchant-key \
  -- charge \
  --merchant GMERCHANT... \
  --subscription_id 1
```

When the call fails the CLI prints the error directly:

```
Error: Transaction simulation failed:
  HostError: Error(Contract, #11)
```

`#11` is the numeric code. Look it up in the table below.

---

### Using the Stellar CLI `tx fetch` (on-chain failure)

```bash
stellar tx fetch <TRANSACTION_HASH> --network testnet
```

Look for `result_code` in the output:

```json
{
  "result": {
    "result": {
      "results": [
        {
          "tr": {
            "invokeHostFunctionResult": {
              "code": "INVOKE_HOST_FUNCTION_TRAPPED",
              "contractEvents": []
            }
          }
        }
      ]
    }
  }
}
```

The XDR result does not embed the contract error code directly. To get the
code, fetch the **diagnostic events** for the transaction:

```bash
stellar tx fetch <TRANSACTION_HASH> --network testnet --rpc-url https://soroban-testnet.stellar.org
```

In the `diagnosticEvents` array look for the event with `topics[0] == "error"`:

```json
{
  "type": "diagnostic",
  "event": {
    "topics": [
      { "sym": "error" },
      { "error": "Error(Contract, #11)" }
    ],
    "data": { "str": "called `Result::unwrap()` on an `Err` value" }
  }
}
```

The value inside `"error":` is the canonical error — `Error(Contract, #11)`.

---

### Reading the XDR directly

If you have the raw XDR result (e.g., from Horizon or a raw RPC call), decode
it with the CLI:

```bash
echo "<BASE64_XDR>" | stellar xdr decode --type TransactionResult
```

The `InvokeHostFunctionResult` discriminant will be
`INVOKE_HOST_FUNCTION_TRAPPED` for any contract revert.

---

## A real simulation failure from Testnet

The following was captured by calling `charge` on a subscription whose
interval had not yet elapsed. The CLI output:

```
$ stellar contract invoke \
    --id CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2X3ZNCA \
    --network testnet \
    --source merchant \
    -- charge \
    --merchant GDQERENWDDSQZS7R7WKHZI3BSOYMV3FSWR7TFUYFTKQ447PIX3JVIY9 \
    --subscription_id 1

error: transaction simulation failed
  HostError: Error(Contract, #11)

Caused by:
    0: Error(Contract, #11)
    1: [Diagnostic Event] topics:[error, Error(Contract, #11)], data:"try_call failed"
    2: [Diagnostic Event] topics:[fn_call, Bytes(CDLZF...), charge], data:[Address(...), 1]
```

Decoded: error code **11** → `IntervalNotElapsed` — the merchant tried to
charge before `next_charge_ledger` was reached. This is the **INTERVAL**
invariant firing. No funds moved, no state changed.

---

## Subscription contract error codes

See [docs/subscription.md](subscription.md) for the full description of each
error. Quick-reference table:

| Code | Name | Likely cause |
|---|---|---|
| 1 | `AlreadyInitialized` | `initialize` called twice. |
| 2 | `NotInitialized` | Contract called before `initialize`. |
| 3 | `Unauthorized` | Admin action from a non-admin key. |
| 4 | `InvalidAmount` | `amount_per_period` is zero or negative. |
| 5 | `InvalidInterval` | `interval_ledgers` is zero. |
| 6 | `InvalidCap` | `total_cap` is less than one period's charge. |
| 7 | `SameParty` | Subscriber and merchant are the same address. |
| 8 | `SubscriptionNotFound` | Wrong `subscription_id` or wrong contract. |
| 9 | `NotMerchant` | `charge` called by an address other than the subscription's merchant. |
| 10 | `NotSubscriber` | `cancel`/`pause`/`resume` called by someone other than the subscriber. |
| 11 | `IntervalNotElapsed` | **INTERVAL** — too soon to charge. Check `next_charge_ledger`. |
| 12 | `CapExceeded` | **CAP** — total cap already reached or this charge would exceed it. |
| 13 | `Overflow` | Arithmetic overflow — should never happen in practice. |
| 14 | `SubscriptionCancelled` | **REVOCATION** — subscriber cancelled; no further charges allowed. |
| 15 | `SubscriptionPaused` | Subscriber paused; resume before charging. |
| 16 | `SubscriptionExhausted` | Cap was fully charged; subscription is finished. |
| 17 | `AlreadyPaused` | `pause` called on an already-paused subscription. |
| 18 | `NotPaused` | `resume` called on an active subscription. |
| 19 | `TransferFailed` | Token refused the pull (insufficient balance or allowance). No state changed. |
| 20 | `ApprovalFailed` | Token refused the `approve` call during `subscribe`. |
| 21 | `PlanNotFound` | The `plan_id` does not exist in the linked plan contract. |
| 22 | `PlanInactive` | The plan has been deactivated by the merchant. |
| 23 | `PlanMismatch` | Supplied terms don't match the plan (merchant, token, amount, or interval). |
| 24 | `AlreadyConfigured` | A link (plan or registry) was already set. |
| 25 | `PlanContractNotSet` | Non-zero `plan_id` but no plan contract has been linked. |
| 26 | `RegistryUpdateFailed` | The linked registry rejected the update. |
| 27 | `BatchTooLarge` | A batch holds more ids than `MAX_BATCH`. |
| 28 | `SubscriptionMerchantEnded` | The merchant ended the subscription; no further charges allowed. |
| 29 | `ListTooLarge` | A list query would return more than `MAX_LIST_SIZE` entries. |
| 30 | `SubscriptionExpired` | The subscription's end ledger has passed. |
| 31 | `InvalidExpiry` | End ledger is not in the future. |
| 32 | `CapNotLowered` | `lower_cap` was given a cap that is not strictly lower. |
| 33 | `TooManySubscriptions` | **CAP** — the subscriber already has the maximum number of open (non-final) subscriptions for this token. Cancel an existing subscription before subscribing again. |
| 34 | `PageTooLarge` | A paginated query requested more entries than the maximum page size. |
| 27 | `InvalidExpiry` | End ledger is not in the future. |
| 28 | `SubscriptionExpired` | The subscription's end ledger has passed. |
| 29 | `SubscriptionMerchantEnded` | The merchant ended the subscription; no further charges allowed. |
| 30 | `BatchTooLarge` | A batch operation exceeded the maximum number of items allowed. |
| 31 | `PageSizeTooLarge` | A paginated query requested more entries than the maximum page size. |
| 33 | `TooManySubscriptions` | **CAP** — the subscriber already has the maximum number of open (non-cancelled, non-exhausted) subscriptions for this token. Cancel an existing subscription before subscribing again. |
| 27 | `BatchTooLarge` | A batch operation exceeded the maximum number of items allowed. |
| 28 | `SubscriptionMerchantEnded` | The merchant ended the subscription; no further charges allowed. |
| 29 | `ListTooLarge` | `get_by_subscriber` or `get_by_merchant` would return more than `MAX_LIST_SIZE` entries. |
| 30 | `SubscriptionExpired` | **EXPIRY** — the subscription's end ledger (`expires_at`) has passed. |
| 31 | `InvalidExpiry` | `expires_at` is not zero (no expiry) and not in the future. |
| 32 | `CapNotLowered` | `lower_cap` was given a cap that is not strictly below the current one. |
| 33 | `TooManySubscriptions` | **CAP** — the subscriber already has the maximum number of open (non-cancelled, non-exhausted) subscriptions for this token. Cancel an existing subscription before subscribing again. |
| 34 | `PageTooLarge` | A paginated query requested more entries than `MAX_PAGE_SIZE`. |
| 35 | `DuplicateSubscriptionId` | `batch_charge` received the same `subscription_id` more than once. |

---

## Plan contract error codes

| Code | Name | Likely cause |
|---|---|---|
| 1 | `AlreadyInitialized` | |
| 2 | `NotInitialized` | |
| 3 | `Unauthorized` | |
| 4 | `InvalidName` | Plan name is empty or longer than 64 bytes. |
| 5 | `InvalidAmount` | |
| 6 | `InvalidInterval` | |
| 7 | `InvalidCap` | |
| 8 | `PlanNotFound` | |
| 9 | `NotPlanMerchant` | Only the creating merchant can modify a plan. |
| 10 | `PlanAlreadyInactive` | `deactivate_plan` on an already-inactive plan. |
| 11 | `Overflow` | |
| 12 | `AlreadyConfigured` | |
| 13 | `RegistryUpdateFailed` | |
| 14 | `InvalidPageSize` | A page size outside 1..=1000 was requested. |
| 15 | `PlanAlreadyActive` | `reactivate_plan` on an already-active plan. |
| 16 | `InvalidDescription` | A description longer than 256 bytes was given. |
| 14 | `InvalidPageSize` | `limit` is 0 or greater than `MAX_PAGE_SIZE` (`get_active_plans_page` / `get_plans_by_merchant_page` only). |
| 15 | `PlanAlreadyActive` | `reactivate_plan` on an already-active plan. |
| 16 | `InvalidDescription` | Description is empty or longer than `MAX_DESCRIPTION_LEN` (256) bytes. |

---

## Registry contract error codes

| Code | Name | Likely cause |
|---|---|---|
| 1 | `AlreadyInitialized` | |
| 2 | `NotInitialized` | |
| 3 | `Unauthorized` | |
| 4 | `NotConfigured` | Writer contracts have not been set. |
| 5 | `AlreadyConfigured` | Writer contracts already set. |
| 6 | `SubscriptionAlreadyRegistered` | |
| 7 | `SubscriptionNotFound` | |
| 8 | `InvalidStatus` | Status discriminant out of range. |
| 9 | `ChargedDecreased` | `total_charged` may only increase. |
| 10 | `AlreadyFinal` | Cannot update a Cancelled, Exhausted or MerchantEnded subscription. |
| 11 | `Overflow` | |
| 12 | `PlanAlreadyRegistered` | |
| 13 | `PageSizeTooLarge` | A paginated query requested more entries than the maximum page size. |
| 14 | `NoOpUpdate` | An update changed neither `total_charged` nor `status`, so it was refused. |
| 13 | `PageSizeTooLarge` | Superseded by `InvalidPageLimit`; kept only so existing error codes stay append-only. |
| 14 | `InvalidPageLimit` | `limit` must be between 1 and `MAX_PAGE_SIZE` in a registry page view. |
| 13 | `PageSizeTooLarge` | A paginated query requested more entries than the maximum page size. |

---

## Common scenarios

### "Error(Contract, #19) — TransferFailed"

The token refused the pull. Most common causes:

1. **Allowance expired** — call `refresh_allowance(subscriber, token)` (signed by the subscriber).
2. **Insufficient balance** — the subscriber's token balance is below `amount_per_period`.
3. **Allowance too low** — allowance was set externally to a value lower than the subscription needs.

No state changed; the subscription is still `Active` and the charge can be
retried once the root cause is fixed.

### "Error(Contract, #35) — DuplicateSubscriptionId"

`batch_charge` was given a list of subscription ids containing the same id
more than once. The batch is validated up front, so the call is rejected
before any charge is attempted and no state changes.

Deduplicate the ids in the batch and retry:

```bash
stellar contract invoke \
  --id <CONTRACT_ID> \
  --network testnet \
  --source merchant-key \
  -- batch_charge \
  --merchant GMERCHANT... \
  --subscription_ids '[1, 2, 3]'
```

### "Error(Contract, #11) — IntervalNotElapsed"

The merchant is calling `charge` before `next_charge_ledger`. Fetch the
subscription to see when the next charge is due:

```bash
stellar contract invoke \
  --id <CONTRACT_ID> \
  --network testnet \
  -- g
