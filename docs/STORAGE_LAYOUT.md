# Stellar Subscriptions Contracts — Storage Layout Reference

This document describes the complete storage layout for all three contracts in the Stellar Subscriptions workspace. It is intended to prevent key collisions and serve as a reference for upgrades and debugging.

## Overview

| Contract | Instance Keys | Persistent Keys |
|----------|--------------|-----------------|
| **registry** | Admin, Writers | Stats, Record(u64), AllChunk(u32), MerchantChunk(Address, u32), StatusMember(u32, u64), Plan(u64), MerchantStats(Address) |
| **subscription** | Admin, NextId, PlanContract, Registry | Sub(u64), BySubscriber(Address), ByMerchant(Address) |
| **plan** | Admin, NextId, Registry | Plan(u64), ByMerchant(Address), AllPlans |

---

## Registry Contract (`contracts/registry`)

### Instance Storage

| Key | Type | Description |
|-----|------|-------------|
| `Admin` | `Address` | Contract administrator |
| `Writers` | `Writers` | Contracts authorized to write (plan, subscription) |

### Persistent Storage

| Key | Type | Description |
|-----|------|-------------|
| `Stats` | `RegistryStats` | Aggregate counters (total subscriptions, plans, etc.). Kept out of instance storage so a quiet registry does not lose its counters with the instance entry. |
| `Record(u64)` | `SubscriptionRecord` | Individual subscription record by ID |
| `AllChunk(u32)` | `Vec<u64>` | Chunk `i` of the registry-wide append-only id index: the ids whose append positions are `[i * INDEX_CHUNK, (i + 1) * INDEX_CHUNK)`. Every chunk except the last is always full, so each entry stays a bounded size (128 ids). |
| `MerchantChunk(Address, u32)` | `Vec<u64>` | Chunk `i` of one merchant's append-only id index, bucketed exactly like `AllChunk`. The registry never removes merchant ids. |
| `StatusMember(u32, u64)` | `bool` | Whether the subscription id's last reported status equals the status code (0 Active, 1 Paused, 2 Cancelled, 3 Exhausted, 4 MerchantEnded). One constant-size entry per (status, id) pair; set on `register_subscription` and moved by `update_subscription` in O(1). Read by `get_sub_records_by_status` and the Active page views. |
| `Plan(u64)` | `bool` | Marks a plan ID as registered/counted (deduplication) |
| `ByStatus(u32)` | `Vec<u64>` | Subscription IDs whose last reported status is the given code (0 Active, 1 Paused, 2 Cancelled, 3 Exhausted, 4 MerchantEnded). Written by `register_subscription` and moved between entries by `update_subscription`. Read by `get_sub_records_by_status`. |
| `ByMerchant(Address)` | `Vec<u64>` | Subscription IDs for this merchant, oldest first |
| `MerchantStats(Address)` | `MerchantStats` | Per-merchant aggregate counters |
| `KeepAliveCursor` | `u32` | Next `AllChunk` chunk for `keep_alive` to extend, so repeated calls cover every chunk |

### Collision Analysis

- **No internal collisions**: Each variant has a distinct discriminant
- **Cross-contract**: Uses different contract address, so no collision possible
- **Plan(u64) vs Record(u64)**: Different contracts, different prefixes — safe

---

## Subscription Contract (`contracts/subscription`)

### Instance Storage

| Key | Type | Description |
|-----|------|-------------|
| `Admin` | `Address` | Contract administrator |
| `NextId` | `u64` | Next subscription ID to assign (starts at 1) |
| `PlanContract` | `Option<Address>` | Linked plan contract address |
| `Registry` | `Option<Address>` | Linked registry contract address |

### Persistent Storage

| Key | Type | Description |
|-----|------|-------------|
| `Sub(u64)` | `Subscription` | Full subscription record by ID |
| `BySubscriber(Address)` | `Vec<u64>` | Subscription IDs created by this subscriber |
| `ByMerchant(Address)` | `Vec<u64>` | Subscription IDs payable to this merchant |

### Collision Analysis

- **No internal collisions**: Distinct discriminants for each variant
- **Sub(u64) vs Plan(u64)**: Different contracts — safe
- **BySubscriber/ByMerchant**: Use `Address` as key — distinct from u64 keys

---

## Plan Contract (`contracts/plan`)

### Instance Storage

| Key | Type | Description |
|-----|------|-------------|
| `Admin` | `Address` | Contract administrator |
| `NextId` | `u64` | Next plan ID to assign (starts at 1) |
| `Registry` | `Option<Address>` | Linked registry contract address |

### Persistent Storage

| Key | Type | Description |
|-----|------|-------------|
| `Plan(u64)` | `Plan` | Plan record by ID |
| `ByMerchant(Address)` | `Vec<u64>` | Plan IDs created by this merchant |
| `AllPlans` | `Vec<u64>` | Ordered list of all plan IDs (oldest first) |

### Collision Analysis

- **No internal collisions**: Distinct discriminants
- **Plan(u64) vs Record(u64) vs Sub(u64)**: Different contracts — safe
- **ByMerchant(Address)**: Uses Address — distinct from u64 keys

---

## Cross-Contract Collision Safety

### Instance vs Persistent
- Instance and persistent storage are separate namespaces in Soroban
- A key in instance storage cannot collide with a key in persistent storage

### Contract Isolation
Each contract has its own storage namespace (keyed by contract address). Keys from different contracts **cannot** collide even if they have identical discriminants and values.

### Discriminant Uniqueness Within Contract
All `DataKey` enums use Rust's default discriminant assignment (0, 1, 2...). Within each contract:
- Registry: 10 variants (Admin=0, Writers=1, Stats=2, Record=3, AllChunk=4, Plan=5, StatusMember=6, MerchantStats=7, MerchantChunk=8, KeepAliveCursor=9)
- Subscription: 7 variants (Admin=0, NextId=1, Sub=2, BySubscriber=3, ByMerchant=4, PlanContract=5, Registry=6)
- Plan: 6 variants (Admin=0, NextId=1, Plan=2, ByMerchant=3, AllPlans=4, Registry=5)

No duplicate discriminants within any single enum.

---

## Upgrade Safety

When upgrading contracts:
1. **Never change the order** of enum variants — this changes discriminants
2. **Never remove variants** — existing data would become unreadable
3. **Only append new variants** at the end of the enum
4. Instance and persistent storage TTLs are extended on every write via `bump_instance` / `bump_persistent`

### Registry layout change (#397)

The registry's legacy single-vector entries (`AllSubscriptions`,
`ByStatus(u32)`, `ByMerchant(Address)`) were replaced by the chunked and keyed
entries listed above, so no single registry entry grows with the number of
subscriptions. This is an intentional storage-layout break, not an append: the
legacy keys are abandoned and never read again, and a deployed registry is
migrated by deploying the new wasm and rebuilding the index from the
subscription contract's calls/events (re-link writers before the first record,
or replay register/update calls). See [registry.md](registry.md) for the
migration plan.

---

## TTL Configuration (All Contracts)

| Storage Tier | Threshold | Extension |
|--------------|-----------|-----------|
| Instance | 6 days (103,680 ledgers) | 7 days (120,960 ledgers) |
| Persistent | 30 days (518,400 ledgers) | 30 days (518,400 ledgers) |

---

## Key Generation Patterns

### Registry
- `Record(id)` — single u64
- `AllChunk(chunk)` — single u32 chunk index
- `MerchantChunk(addr, chunk)` — Address (32 bytes) plus u32 chunk index
- `StatusMember(status, id)` — u32 status code plus u64 id
- `Plan(plan_id)` — single u64
- `MerchantStats(addr)` — Address (32 bytes)
- `Stats`, `KeepAliveCursor` — static

### Subscription
- `Sub(id)` — single u64
- `BySubscriber(addr)` — Address (32 bytes)
- `ByMerchant(addr)` — Address (32 bytes)

### Plan
- `Plan(id)` — single u64
- `ByMerchant(addr)` — Address (32 bytes)
- `AllPlans` — static

---

## Verification Checklist

- [ ] All `DataKey` enums have unique discriminants per contract
- [ ] No variant removed or reordered in existing enums
- [ ] Instance/persistent separation maintained
- [ ] TTL bumping implemented for all keys
- [ ] Cross-contract isolation verified (different contract addresses)
- [ ] Documentation updated with any new keys

---

*Generated for issue #82 — Review storage keys for collisions and document layout*