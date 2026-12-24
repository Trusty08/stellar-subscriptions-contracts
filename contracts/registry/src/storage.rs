use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::{
    errors::Error,
    types::{MerchantStats, RegistryStats, SubscriptionRecord, Writers, STATUS_ACTIVE,
        STATUS_MERCHANT_ENDED},
};

use common::{
    INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD,
};

/// Chunk entries extended by a single `keep_indexes_alive` call. Repeated
/// calls advance the stored cursor, so every chunk is eventually covered even
/// for a registry with more chunks than one window.
const KEEP_ALIVE_CHUNK_WINDOW: u32 = 64;

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    /// Instance: configured admin.
    Admin,
    /// Instance: contracts allowed to write.
    Writers,
    /// Persistent: aggregate counters. Kept out of instance storage so they
    /// are not archived together with the instance's 30-day TTL, and can be
    /// extended by `keep_alive` on their own.
    /// are not archived together with the instance's TTL.
    Stats,
    /// Persistent: one subscription's record.
    Record(u64),
    /// Persistent: chunk `i` of the registry-wide append-only id index.
    /// Chunk `i` holds the ids whose append positions are
    /// `[i * INDEX_CHUNK, (i + 1) * INDEX_CHUNK)`; every chunk except the
    /// last is always full, so each entry stays a bounded size.
    AllChunk(u32),
    /// Persistent: marks a plan id as counted.
    Plan(u64),
    /// Persistent: ids of subscriptions whose last reported status is the
    /// given status code, in the order they entered that status.
    ByStatus(u32),
    /// Persistent: whether the subscription id's last reported status equals
    /// this status code. One constant-size entry per (status, id) pair,
    /// added and removed in O(1).
    StatusMember(u32, u64),
    /// Persistent: per-merchant counters.
    MerchantStats(Address),
    /// Persistent: chunk `i` of one merchant's append-only id index, bucketed
    /// exactly like `AllChunk` but scoped to the merchant. The registry never
    /// removes merchant ids, so these chunks are append-only too.
    MerchantChunk(Address, u32),
    /// Persistent: next chunk to extend when `keep_indexes_alive` runs.
    KeepAliveCursor,
}

pub fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
}

fn bump_persistent(env: &Env, key: &DataKey) {
    env.storage().persistent().extend_ttl(
        key,
        PERSISTENT_LIFETIME_THRESHOLD,
        PERSISTENT_BUMP_AMOUNT,
    );
}

pub fn has_admin(env: &Env) -> bool {
    env.storage().instance().has(&DataKey::Admin)
}

pub fn write_admin(env: &Env, admin: &Address) {
    env.storage().instance().set(&DataKey::Admin, admin);
}

pub fn read_admin(env: &Env) -> Result<Address, Error> {
    env.storage()
        .instance()
        .get(&DataKey::Admin)
        .ok_or(Error::NotInitialized)
}

pub fn has_writers(env: &Env) -> bool {
    env.storage().instance().has(&DataKey::Writers)
}

pub fn write_writers(env: &Env, writers: &Writers) {
    env.storage().instance().set(&DataKey::Writers, writers);
}

pub fn read_writers(env: &Env) -> Result<Writers, Error> {
    env.storage()
        .instance()
        .get(&DataKey::Writers)
        .ok_or(Error::NotConfigured)
}

pub fn read_stats(env: &Env) -> RegistryStats {
    let key = DataKey::Stats;
    match env.storage().persistent().get(&key) {
        Some(stats) => {
            bump_persistent(env, &key);
            stats
        }
        None => RegistryStats::default(),
    }
}

pub fn write_stats(env: &Env, stats: &RegistryStats) {
    let key = DataKey::Stats;
    env.storage().persistent().set(&key, stats);
    bump_persistent(env, &key);
}

pub fn read_merchant_stats(env: &Env, merchant: &Address) -> MerchantStats {
    let key = DataKey::MerchantStats(merchant.clone());
    match env.storage().persistent().get(&key) {
        Some(stats) => {
            bump_persistent(env, &key);
            stats
        }
        None => MerchantStats::default(),
    }
}

pub fn write_merchant_stats(env: &Env, merchant: &Address, stats: &MerchantStats) {
    let key = DataKey::MerchantStats(merchant.clone());
    env.storage().persistent().set(&key, stats);
    bump_persistent(env, &key);
}

pub fn has_record(env: &Env, id: u64) -> bool {
    env.storage().persistent().has(&DataKey::Record(id))
}

pub fn read_record(env: &Env, id: u64) -> Result<SubscriptionRecord, Error> {
    let key = DataKey::Record(id);
    let record = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(Error::SubscriptionNotFound)?;
    bump_persistent(env, &key);
    Ok(record)
}

pub fn write_record(env: &Env, record: &SubscriptionRecord) {
    let key = DataKey::Record(record.id);
    env.storage().persistent().set(&key, record);
    bump_persistent(env, &key);
}

/// Split an append position of a chunked index into its `(chunk, offset)`
/// pair. Positions come from u64 counters while chunk indexes are u32
/// storage keys, so the division runs in u64 and the narrowing is checked.
pub fn chunk_position(position: u64) -> Result<(u32, u32), Error> {
    let divisor = u64::from(crate::INDEX_CHUNK);
    let chunk = u32::try_from(position / divisor).map_err(|_| Error::Overflow)?;
    let offset = u32::try_from(position % divisor).map_err(|_| Error::Overflow)?;
    Ok((chunk, offset))
}

/// Number of chunk entries an append-only index of `total` ids occupies.
fn chunk_count(total: u64) -> Result<u32, Error> {
    let divisor = u64::from(crate::INDEX_CHUNK);
    let count = total
        .checked_add(divisor - 1)
        .ok_or(Error::Overflow)?
        / divisor;
    u32::try_from(count).map_err(|_| Error::Overflow)
}

/// Number of registry-wide chunk entries, derived from the total subscription
/// counter.
pub fn all_chunk_count(env: &Env) -> Result<u32, Error> {
    chunk_count(read_stats(env).total_subscriptions)
}

/// Number of one merchant's chunk entries, derived from that merchant's
/// subscription counter.
pub fn merchant_chunk_count(env: &Env, merchant: &Address) -> Result<u32, Error> {
    chunk_count(read_merchant_stats(env, merchant).subscriptions)
}

/// Read one chunk of a chunked id index. A chunk that was never written reads
/// as empty, and only an entry that exists gets its TTL extended.
pub fn read_index_chunk(env: &Env, key: &DataKey) -> Vec<u64> {
    let ids: Option<Vec<u64>> = env.storage().persistent().get(key);
    match ids {
        Some(ids) => {
            bump_persistent(env, key);
            ids
        }
        None => Vec::new(env),
    }
}

fn write_index_chunk(env: &Env, key: &DataKey, ids: &Vec<u64>) {
    env.storage().persistent().set(key, ids);
    bump_persistent(env, key);
}

/// Extend the TTL of the aggregate `Stats` counters if they exist. They are
/// otherwise bumped only by a registration, plan count or update, so a quiet
/// registry could archive them (issue #398).
pub fn keep_stats_alive(env: &Env) {
    let key = DataKey::Stats;
    if env.storage().persistent().has(&key) {
        bump_persistent(env, &key);
    }
}

/// Extend the TTL of every `ByStatus` index that exists. Each status has its
/// own key, so a status nobody transitions into or out of is otherwise only
/// bumped while records still move (issue #398).
pub fn keep_status_indexes_alive(env: &Env) {
    for status in STATUS_ACTIVE..=STATUS_MERCHANT_ENDED {
        let key = DataKey::ByStatus(status);
        if env.storage().persistent().has(&key) {
            bump_persistent(env, &key);
        }
    }
}

pub fn push_id(env: &Env, id: u64) {
    let key = DataKey::AllSubscriptions;
    let mut ids = read_all_ids(env);
/// Append `id` to the registry-wide index at append position `position`.
///
/// `position` is the 0-based count of ids already in the index, so chunk
/// `position / INDEX_CHUNK` receives the id at offset
/// `position % INDEX_CHUNK` and every chunk except the last stays full.
pub fn append_all_id(env: &Env, position: u64, id: u64) -> Result<(), Error> {
    let (chunk, _) = chunk_position(position)?;
    let key = DataKey::AllChunk(chunk);
    let mut ids = read_index_chunk(env, &key);
    ids.push_back(id);
    write_index_chunk(env, &key, &ids);
    Ok(())
}

/// Append `id` to `merchant`'s index at that merchant's append position
/// `position`, bucketed exactly like [`append_all_id`].
pub fn append_merchant_id(
    env: &Env,
    merchant: &Address,
    position: u64,
    id: u64,
) -> Result<(), Error> {
    let (chunk, _) = chunk_position(position)?;
    let key = DataKey::MerchantChunk(merchant.clone(), chunk);
    let mut ids = read_index_chunk(env, &key);
    ids.push_back(id);
    write_index_chunk(env, &key, &ids);
    Ok(())
}

/// Record that `id`'s last reported status is `status`.
pub fn set_status_member(env: &Env, status: u32, id: u64) {
    let key = DataKey::StatusMember(status, id);
    env.storage().persistent().set(&key, &true);
    bump_persistent(env, &key);
}

/// Forget a recorded status for `id`. Removing an entry that was never set is
/// a no-op, so a transition never has to read the old membership first.
pub fn remove_status_member(env: &Env, status: u32, id: u64) {
    env.storage().persistent().remove(&DataKey::StatusMember(status, id));
}

/// Whether `id`'s last reported status is `status`. A membership read needs
/// no TTL bump of its own because it never resurrects archived history: the
/// chunk and record entries a page walks are the ones that carry the data.
pub fn has_status_member(env: &Env, status: u32, id: u64) -> bool {
    env.storage()
        .persistent()
        .has(&DataKey::StatusMember(status, id))
}

/// Mark a plan as counted. Returns false if it already was.
pub fn mark_plan(env: &Env, plan_id: u64) -> bool {
    let key = DataKey::Plan(plan_id);
    if env.storage().persistent().has(&key) {
        return false;
    }
    env.storage().persistent().set(&key, &true);
    bump_persistent(env, &key);
    true
}

/// Extend the TTL of the aggregate `Stats` entry and of a bounded window of
/// the registry-wide chunk entries, advancing the stored cursor so repeated
/// calls eventually cover every chunk. Chunks past the end of the index, and
/// a registry with no subscriptions at all, are left untouched.
///
/// Merchant chunk entries and records are bumped whenever a page or a write
/// touches them, so a quiet merchant's pages keep its history alive.
pub fn keep_indexes_alive(env: &Env) {
    let stats = read_stats(env);
    let Ok(chunks) = chunk_count(stats.total_subscriptions) else {
        return;
    };
    if chunks == 0 {
        return;
    }
    let cursor_key = DataKey::KeepAliveCursor;
    let stored: Option<u32> = env.storage().persistent().get(&cursor_key);
    let mut cursor = stored.unwrap_or(0);
    if cursor >= chunks {
        cursor = 0;
    }
    let end = cursor
        .saturating_add(KEEP_ALIVE_CHUNK_WINDOW)
        .min(chunks);
    for chunk in cursor..end {
        let key = DataKey::AllChunk(chunk);
        if env.storage().persistent().has(&key) {
            bump_persistent(env, &key);
        }
    }
    let next = if end >= chunks { 0 } else { end };
    env.storage().persistent().set(&cursor_key, &next);
    bump_persistent(env, &cursor_key);
}
