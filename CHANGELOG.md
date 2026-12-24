# Changelog

Notable changes to the contracts. Contract error codes and status
discriminants are append-only and never renumbered.

## Unreleased

### Unreleased (issues #398-#401)

### Changed
- Registry: `update_subscription` now refuses a report that changes neither
  `total_charged` nor `status` with the new `NoOpUpdate` error (code 14),
  instead of recounting nothing and emitting another `subscription_updated`
  event. The subscription contract no longer reports to the registry from
  `lower_cap`, which never changes an indexed value.
- Registry: `keep_alive` now also extends the TTL of the aggregate `Stats`
  counters and of every `ByStatus` index entry, in addition to the instance
  entry and the `AllSubscriptions` history. It still does not cover
  per-subscription records, per-merchant counters and indexes, or plan marks;
  see `docs/ttl-and-archival.md`.

### Added
- Registry event `subscription_registered` now carries the payment token as
  a data field, so indexers learn the token without reading the record.
- Property test coverage: the registry's fold test now drives several
  merchants at once and includes `MerchantEnded` transitions, asserting that
  per-merchant `MerchantStats` equal a fold over that merchant's records.
- Subscription error codes `TooManySubscriptions`, `PageTooLarge` and
  `DuplicateSubscriptionId` now hold distinct codes (33, 34, 35); code 32 is
  `CapNotLowered`. Codes remain append-only otherwise.

### Fixed
- Restored the contract/test suites to build and lint cleanly: cross-contract
  client traits return `Result` like the entry points they call, the plan
  contract's registry integration tests are compiled again, duplicated
  helper functions moved back to `helpers.rs`, `docs/errors.md` and
  `docs/errors.json` list every current code, and several test files that had
  drifted onto an older contract API were rewritten against the current one.
### CI / tooling
- Added `rust-version = "1.91.0"` to every crate's `Cargo.toml` and to the
  workspace root. This is the floor set by `soroban-sdk 27.0.6`. Update it
  whenever the dependency raises its own floor. Closes #117.
- Added an `msrv` CI job in `.github/workflows/ci.yml` that installs Rust
  1.91.0 and runs `cargo check --workspace --all-targets` on that toolchain,
  alongside the existing stable job. Closes #117.
- `scripts/verify-testnet.sh`: added `--json` flag (emits a JSON array of
  per-check result objects to stdout; human text goes to stderr) and
  `--cleanup` flag (cancels every subscription opened by the run that is not
  already in a final state). Closes #120.
- `testnet-keepalive.yml`: the weekly keepalive now passes `--json --cleanup`
  to `verify-testnet.sh`, uploads the JSON output as an artifact, and writes
  a formatted summary to the GitHub Actions step summary. Closes #120, #331.

### Interface summary (0.2.0)
- Subscription entry points added since 0.1.0: `subscribe_simple`,
  `subscribe_until`, `batch_charge_soft`, `charge_status`, `is_chargeable`,
  `remaining_cap`, `get_by_subscriber`, `get_by_merchant`; registry status
  `STATUS_MERCHANT_ENDED`. See the Added list below for details.
- Errors are append-only; see `docs/errors.md` for the current codes
  (for example `InvalidExpiry`, `ListTooLarge`, `PageSizeTooLarge`).
- Release tags: `.github/workflows/release.yml` runs on any tag matching
  `v*` (for example `v0.2.0`), builds the three contract wasm files with the
  pinned toolchain and attaches them to a GitHub release. Tag format is
  `v<major>.<minor>.<patch>`.
- Maintainers tag with: `git tag -a v0.2.0 -m "Interface 0.2.0" && git push origin v0.2.0`

### Changed
- **Event data change:** the `cancelled` and `merchant_ended` events now carry
  a `ledger` (`u32`) data field, first in their data arrays, recording the
  ledger the state change took effect in — the same field, type and position
  the `paused` event already had. All three state-change events now follow one
  convention, so consumers no longer mix event metadata and event data.
  Indexers reading those data arrays must shift their field offsets by one;
  topic decoding is unchanged. See [docs/events.md](docs/events.md).
- **ABI break:** `subscribe` now takes a required `trial_ledgers: u32`
  argument. Callers compiled against the old signature (testnet scripts, CLI
  examples) must be rebuilt or they fail with a decode error.
  **Migration:** callers that don't need a trial should either call the new
  `subscribe_simple(env, subscriber, merchant, token, amount_per_period,
  interval_ledgers, total_cap, plan_id)` overload, which forwards to
  `subscribe` with `trial_ledgers = 0`, or pass `trial_ledgers = 0`
  explicitly to `subscribe`.
- **ABI break:** `get_by_plan_page`'s offset parameter is renamed from
  `start` to `offset`, matching `get_by_subscriber_page` and
  `get_by_merchant_page`. Generated clients and callers passing `start` must
  be updated.
- Page views now reject a `limit` above the contract's `MAX_PAGE_SIZE` with
  `Error::PageTooLarge`, instead of letting the host fail with a budget
  error. Callers requesting more entries must page through the results.
- Plan views (`get_by_plan`, `get_by_plan_page`, and the plan subscription
  count) no longer list final subscriptions; Cancelled, Exhausted and
  MerchantEnded subscriptions are dropped from the plan index. See
  [docs/subscription.md](docs/subscription.md).

### Fixed
- Registry no longer refuses the report a subscriber's `cancel` of a
  merchant-ended subscription sends: `update_subscription` accepts the single
  MerchantEnded (4) to Cancelled (2) transition, so the registry mirrors the
  subscription contract's final status instead of returning `AlreadyFinal`
  and leaving the two contracts disagreeing forever (`cancelled` events now
  carry `registry_updated: true` on that path). See
  [docs/registry.md](docs/registry.md). (#391)
- Subscription contract library builds again: `helpers.rs` duplicated private
  helpers that `lib.rs` also defines, four appended error variants shared
  discriminant 32, and `events.rs` lacked a `String` import.

### Added
- Events for the one-time admin links: the subscription contract emits
  `plan_contract_linked` (`set_plan_contract`) and `registry_linked`
  (`set_registry`), the plan contract emits `registry_linked`
  (`set_registry`), and the registry emits `writers_set` (`set_writers`).
  Each event carries the admin (where there is one) and the linked contract
  addresses, so indexers and auditors can observe every link exactly once.
  A rejected link emits nothing. See [docs/events.md](docs/events.md).
- `subscribe_simple`: convenience overload of `subscribe` with no trial
  period, for backward-compatible callers.
- `batch_charge_soft`: charges many subscriptions in one call, skipping
  entries that fail instead of aborting the whole batch.
- Registry status `STATUS_MERCHANT_ENDED`: the merchant can end a
  subscription, which is final and mirrored to the registry as status 4.
- `scripts/verify-testnet.sh` and `make verify`: prove CAP, INTERVAL and
  REVOCATION against a live deployment. 20 of 20 checks pass on Testnet;
  see [DEPLOYMENTS.md](DEPLOYMENTS.md).
- [SECURITY.md](SECURITY.md): guarantees, trust assumptions, known limits and
  how to report a problem.
- Tests: a subscriber can stop charges by zeroing the token allowance, an
  allowance below one period blocks charging until restored, the allowance
  caps charges even when the cap would allow more, and a token that panics
  cannot stop a subscriber from cancelling.
- Tests and design note (#385, #386): document that `resume` succeeds after
  `expires_at` while `charge` still rejects with `SubscriptionExpired`, and
  that `allowance::outstanding` continues to count expired non-final
  subscriptions until cancelled to avoid simulation-vs-submission drift on
  nested token `approve` calls. See
  [docs/design/385-386-expiry-resume-and-allowance.md](docs/design/385-386-expiry-resume-and-allowance.md).
- CI runs the invariant fuzz test 500 cases deep; `PROPTEST_CASES` sets the
  depth locally (default 48).

### Fixed
- Registry: `get_sub_records_by_status` accepts `STATUS_MERCHANT_ENDED` (4),
  which the registry already indexes, instead of returning `InvalidStatus`.
### Registry index scale and paging (#394, #395, #396, #397)
- Registry storage layout changed: the registry-wide and per-merchant id
  indexes are bucketed into constant-size chunk entries (`AllChunk(u32)`,
  `MerchantChunk(Address, u32)`, `INDEX_CHUNK` = 128 ids each) and status
  membership is a keyed `StatusMember(u32, u64)` entry, so no single
  persistent entry grows with the number of subscriptions (#397).
- Status transitions now cost two constant-size entry writes instead of
  rewriting an O(n) vector per change (#396).
- `get_active_subscriptions_page` and `get_sub_records_by_status` page over
  the registered-id list with cursor/window semantics — a window with no
  matching ids returns an empty page and the caller advances `start` by the
  window size — documented in `docs/registry.md` (#395).
- Every registry page view, including `get_sub_records_by_merchant` which was
  previously uncapped, rejects `limit = 0` and `limit > MAX_PAGE_SIZE` with the
  new error code 14 `InvalidPageLimit`; code 13 `PageSizeTooLarge` is
  superseded and kept only so existing error codes stay append-only (#394).
- No entry-point signatures changed. Because the registry's state is fully
  derived from the subscription contract's calls/events, deployed registries
  migrate by deploying the new wasm and rebuilding the index (re-link writers
  before the first record, or replay register/update calls from events); see
  `docs/registry.md`.

## 0.1.0 (Testnet, 2026-09-15)

### Added
- **Subscription** contract: `subscribe`, `charge`, `cancel`, `pause`,
  `resume`, `refresh_allowance`, views, and events for every state change.
  CAP, INTERVAL and REVOCATION enforced in `charge()` with checked arithmetic.
- **Plan** contract: merchant billing plans with deactivation.
- **Registry** contract: plan and subscription index with aggregate stats,
  writable only by the linked contracts.
- `scripts/deploy.sh`: deploy, initialize and link all three, with an
  optional live demo.

### Fixed
- Allowance expiry is aligned to a ledger window so the `approve` a wallet
  signs during simulation still matches when the transaction lands. Before
  this, `subscribe` passed simulation and then failed on submission.
