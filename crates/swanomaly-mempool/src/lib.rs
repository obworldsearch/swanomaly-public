//! # swanomaly-mempool
//!
//! The node's transaction pool (§6.14, Appendix A.5):
//!
//! - every transaction passes the stateless consensus checks (signatures, fee floor of
//!   10 cygnets per serialised byte) and the policy relay floor before it enters;
//! - a transaction with the same sender and nonce replaces another only with a fee at least 10%
//!   higher (replace-by-fee);
//! - the pool holds at most 300 MB; above that the lowest fee rate leaves first, together with
//!   the same sender's later nonces, which could no longer execute;
//! - templates take the best fee rate among each sender's next executable nonce, so a sender's
//!   transactions always appear in nonce order.
//!
//! Fee rates are compared exactly by cross-multiplication; ties go to the earlier arrival, then
//! to the lower transaction id, so the pool is deterministic. The pool never decides validity:
//! template assembly re-executes every transaction (`swanomaly_state::transition::assemble`).

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::cast_possible_truncation))]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use swanomaly_consensus::emission::spendable;
use swanomaly_primitives::Address;
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::params::{MEMPOOL_MAX_BYTES, MIN_RELAY_FEE_PER_BYTE, RBF_MIN_INCREASE_PERCENT};
use swanomaly_primitives::state::Account;
use swanomaly_primitives::transaction::{SignedTransaction, TxKind};
use swanomaly_state::exec::{check_stateless, encoded_len};
use swanomaly_state::{Overlay, Store, TxError};

/// Pool settings. Defaults are the policy values of Appendix A.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MempoolConfig {
    /// Chain id of the network.
    pub chain_id: u32,
    /// Capacity in serialised bytes (300 MB).
    pub max_bytes: usize,
    /// Relay floor in cygnets per byte (10).
    pub min_fee_per_byte: u64,
    /// Replace-by-fee minimum increase in percent (10).
    pub rbf_percent: u64,
    /// Largest accepted gap above the account nonce (policy, ADR 0013).
    pub max_nonce_gap: u64,
}

impl MempoolConfig {
    /// Appendix A.5 defaults for a chain.
    #[must_use]
    pub const fn new(chain_id: u32) -> MempoolConfig {
        MempoolConfig {
            chain_id,
            max_bytes: MEMPOOL_MAX_BYTES,
            min_fee_per_byte: MIN_RELAY_FEE_PER_BYTE,
            rbf_percent: RBF_MIN_INCREASE_PERCENT,
            max_nonce_gap: 64,
        }
    }
}

/// Why a transaction was not accepted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MempoolError {
    /// Fails a stateless consensus check.
    #[error("invalid: {0}")]
    Invalid(TxError),
    /// Already in the pool.
    #[error("already known")]
    Duplicate,
    /// Fee rate under the relay floor.
    #[error("fee rate under the relay floor")]
    BelowRelayFee,
    /// Nonce already used on chain.
    #[error("nonce already used")]
    StaleNonce,
    /// Nonce too far above the account nonce.
    #[error("nonce gap too large")]
    NonceGap,
    /// Replacement fee less than 10% above the replaced transaction.
    #[error("replacement fee too low")]
    Underpriced,
    /// The sender's pending spending exceeds its spendable balance.
    #[error("insufficient spendable balance")]
    InsufficientFunds,
    /// The pool is full of transactions paying a higher fee rate.
    #[error("pool full")]
    Full,
}

/// Read access to accounts at the current tip.
pub trait AccountView {
    /// Account at the tip (default when absent).
    fn account(&self, address: &Address) -> Account;
    /// Height of the next block.
    fn next_height(&self) -> u64;
    /// What this address may spend in the next block (ADR 0087): by default the balance minus the
    /// testnet vesting. `sponsor` is true for a `SponsorTable` transaction, which may also spend
    /// the founder's vesting coins.
    fn spendable(&self, _address: &Address, account: &Account, _sponsor: bool) -> u64 {
        spendable(account.balance, account.vesting.as_ref(), self.next_height())
    }
}

/// A committed store seen at a given next height.
#[derive(Debug, Clone, Copy)]
pub struct StoreView<'a> {
    /// The state at the tip.
    pub store: &'a Store,
    /// Height of the next block.
    pub next_height: u64,
}

impl AccountView for StoreView<'_> {
    fn account(&self, address: &Address) -> Account {
        Overlay::new(self.store).account(address).unwrap_or_default()
    }
    fn next_height(&self) -> u64 {
        self.next_height
    }
    fn spendable(&self, address: &Address, account: &Account, sponsor: bool) -> u64 {
        Overlay::new(self.store).spendable(address, account, self.next_height, sponsor).unwrap_or(0)
    }
}

/// Exact fee rate with deterministic tie-breaks: higher fee per byte is greater; at equal rates
/// the earlier arrival (lower sequence), then the lower id, is greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Priority {
    fee: u64,
    size: u64,
    seq: u64,
    id: Hash,
}

impl Ord for Priority {
    fn cmp(&self, other: &Self) -> Ordering {
        let left = u128::from(self.fee) * u128::from(other.size);
        let right = u128::from(other.fee) * u128::from(self.size);
        left.cmp(&right).then_with(|| other.seq.cmp(&self.seq)).then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for Priority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone)]
struct Entry {
    stx: SignedTransaction,
    priority: Priority,
    spend: u64,
}

impl Entry {
    fn sender(&self) -> Address {
        self.stx.tx.sender
    }
    fn nonce(&self) -> u64 {
        self.stx.tx.nonce
    }
}

/// Cygnets a transaction can move out of its sender: fee plus amount.
fn spend_of(stx: &SignedTransaction) -> u64 {
    let amount = match &stx.tx.kind {
        TxKind::Transfer { amount, .. } | TxKind::SponsorTable { amount, .. } => *amount,
        _ => 0,
    };
    stx.tx.fee.saturating_add(amount)
}

/// The transaction pool.
#[derive(Debug, Clone)]
pub struct Mempool {
    config: MempoolConfig,
    entries: BTreeMap<Hash, Entry>,
    by_sender: BTreeMap<Address, BTreeMap<u64, Hash>>,
    by_priority: BTreeSet<Priority>,
    bytes: usize,
    seq: u64,
}

impl Mempool {
    /// An empty pool.
    #[must_use]
    pub fn new(config: MempoolConfig) -> Mempool {
        Mempool {
            config,
            entries: BTreeMap::new(),
            by_sender: BTreeMap::new(),
            by_priority: BTreeSet::new(),
            bytes: 0,
            seq: 0,
        }
    }

    /// Number of transactions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the pool is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Serialised bytes held.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// A pooled transaction whose id starts with `short` (compact-block reconstruction, §6.17).
    #[must_use]
    pub fn find_short(&self, short: &[u8; 8]) -> Option<SignedTransaction> {
        let mut lo = [0u8; 32];
        lo[..8].copy_from_slice(short);
        let mut hi = [0xFFu8; 32];
        hi[..8].copy_from_slice(short);
        self.entries.range(lo..=hi).next().map(|(_, e)| e.stx.clone())
    }

    /// Whether a transaction id is pooled.
    #[must_use]
    pub fn contains(&self, id: &Hash) -> bool {
        self.entries.contains_key(id)
    }

    /// Adds a transaction. Returns its id and the ids it replaced or evicted.
    pub fn insert(
        &mut self,
        stx: SignedTransaction,
        view: &impl AccountView,
    ) -> Result<(Hash, Vec<Hash>), MempoolError> {
        let id = check_stateless(&stx, self.config.chain_id).map_err(MempoolError::Invalid)?;
        if self.entries.contains_key(&id) {
            return Err(MempoolError::Duplicate);
        }
        let size = encoded_len(&stx).map_err(MempoolError::Invalid)?;
        let size64 = u64::try_from(size).unwrap_or(u64::MAX);
        if u128::from(stx.tx.fee) < u128::from(size64) * u128::from(self.config.min_fee_per_byte) {
            return Err(MempoolError::BelowRelayFee);
        }
        let sender = stx.tx.sender;
        let nonce = stx.tx.nonce;
        let account = view.account(&sender);
        if nonce < account.nonce {
            return Err(MempoolError::StaleNonce);
        }
        if nonce > account.nonce.saturating_add(self.config.max_nonce_gap) {
            return Err(MempoolError::NonceGap);
        }
        let replaced = self.by_sender.get(&sender).and_then(|m| m.get(&nonce)).copied();
        if let Some(old) = replaced.and_then(|r| self.entries.get(&r)) {
            let needed = u128::from(old.stx.tx.fee) * u128::from(100 + self.config.rbf_percent);
            if u128::from(stx.tx.fee) * 100 < needed {
                return Err(MempoolError::Underpriced);
            }
        }
        // Pending spending of this sender up to this nonce must fit its spendable balance.
        let spend = spend_of(&stx);
        let earlier: u64 = self
            .by_sender
            .get(&sender)
            .map_or(0, |m| m.range(..nonce).filter_map(|(_, h)| self.entries.get(h)).map(|e| e.spend).sum());
        let free = view.spendable(&sender, &account, matches!(stx.tx.kind, TxKind::SponsorTable { .. }));
        if earlier.saturating_add(spend) > free {
            return Err(MempoolError::InsufficientFunds);
        }

        let mut removed = Vec::new();
        if let Some(r) = replaced {
            self.remove(&r);
            removed.push(r);
        }
        let priority = Priority { fee: stx.tx.fee, size: size64, seq: self.seq, id };
        self.seq += 1;
        self.by_priority.insert(priority);
        self.by_sender.entry(sender).or_default().insert(nonce, id);
        self.entries.insert(id, Entry { stx, priority, spend });
        self.bytes += size;

        while self.bytes > self.config.max_bytes {
            let Some(lowest) = self.by_priority.first().copied() else { break };
            let evicted = self.remove_with_descendants(&lowest.id);
            let hit_new = evicted.contains(&id);
            removed.extend(evicted);
            if hit_new {
                return Err(MempoolError::Full);
            }
        }
        Ok((id, removed))
    }

    fn remove(&mut self, id: &Hash) -> Option<Entry> {
        let entry = self.entries.remove(id)?;
        self.by_priority.remove(&entry.priority);
        if let Some(m) = self.by_sender.get_mut(&entry.sender()) {
            m.remove(&entry.nonce());
            if m.is_empty() {
                self.by_sender.remove(&entry.sender());
            }
        }
        self.bytes = self.bytes.saturating_sub(usize::try_from(entry.priority.size).unwrap_or(usize::MAX));
        Some(entry)
    }

    /// Removes a transaction and the same sender's later nonces (a transaction the chain refused, which would otherwise keep its nonce
    /// and make a replacement answer `replacement fee too low`). Returns the removed ids.
    pub fn drop_with_descendants(&mut self, id: &Hash) -> Vec<Hash> {
        self.remove_with_descendants(id)
    }

    /// Removes a transaction and the same sender's later nonces.
    fn remove_with_descendants(&mut self, id: &Hash) -> Vec<Hash> {
        let Some(entry) = self.entries.get(id) else { return Vec::new() };
        let (sender, nonce) = (entry.sender(), entry.nonce());
        let ids: Vec<Hash> =
            self.by_sender.get(&sender).map_or_else(Vec::new, |m| m.range(nonce..).map(|(_, h)| *h).collect());
        for h in &ids {
            self.remove(h);
        }
        ids
    }

    /// Transactions for a template, best fee rate first among each sender's next executable
    /// nonce, within `max_bytes`.
    #[must_use]
    pub fn select(&self, view: &impl AccountView, max_bytes: usize) -> Vec<SignedTransaction> {
        let mut heap: BinaryHeap<(Priority, Address)> = BinaryHeap::new();
        let mut next: BTreeMap<Address, u64> = BTreeMap::new();
        for (sender, nonces) in &self.by_sender {
            let n = view.account(sender).nonce;
            next.insert(*sender, n);
            if let Some(e) = nonces.get(&n).and_then(|h| self.entries.get(h)) {
                heap.push((e.priority, *sender));
            }
        }
        let mut out = Vec::new();
        let mut used = 0usize;
        while let Some((p, sender)) = heap.pop() {
            let Some(entry) = self.entries.get(&p.id) else { continue };
            let size = usize::try_from(p.size).unwrap_or(usize::MAX);
            if used.saturating_add(size) > max_bytes {
                // Later nonces of this sender cannot be included without this one.
                continue;
            }
            used += size;
            out.push(entry.stx.clone());
            let n = entry.nonce() + 1;
            next.insert(sender, n);
            if let Some(e) = self.by_sender.get(&sender).and_then(|m| m.get(&n)).and_then(|h| self.entries.get(h)) {
                heap.push((e.priority, sender));
            }
        }
        out
    }

    /// Drops the transactions of a new block and every pooled nonce the chain has used.
    pub fn on_block(&mut self, included: &[SignedTransaction], view: &impl AccountView) -> Vec<Hash> {
        let mut removed = Vec::new();
        for stx in included {
            if let Ok(id) = stx.tx.id()
                && self.remove(&id).is_some()
            {
                removed.push(id);
            }
        }
        let senders: Vec<Address> = self.by_sender.keys().copied().collect();
        for sender in senders {
            let current = view.account(&sender).nonce;
            let stale: Vec<Hash> =
                self.by_sender.get(&sender).map_or_else(Vec::new, |m| m.range(..current).map(|(_, h)| *h).collect());
            for h in stale {
                self.remove(&h);
                removed.push(h);
            }
        }
        removed
    }

    /// Returns the transactions of disconnected blocks to the pool after a reorganisation.
    /// Transactions that no longer fit are dropped silently.
    pub fn readd(&mut self, transactions: Vec<SignedTransaction>, view: &impl AccountView) {
        for stx in transactions {
            let _ = self.insert(stx, view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_consensus::rules::minimum_fee;
    use swanomaly_crypto::ed25519::KeyPair;
    use swanomaly_primitives::hash::encode;
    use swanomaly_primitives::transaction::{KeySignature, Transaction};

    const CHAIN: u32 = 3;

    struct View(BTreeMap<Address, Account>);

    impl AccountView for View {
        fn account(&self, address: &Address) -> Account {
            self.0.get(address).cloned().unwrap_or_default()
        }
        fn next_height(&self) -> u64 {
            10
        }
    }

    fn key(i: u8) -> KeyPair {
        KeyPair::from_secret(&[i; 32])
    }

    fn view(accounts: &[(u8, u64, u64)]) -> View {
        View(
            accounts
                .iter()
                .map(|(k, balance, nonce)| {
                    (key(*k).address(), Account { balance: *balance, nonce: *nonce, ..Account::default() })
                })
                .collect(),
        )
    }

    /// A transfer paying `tip` cygnets above the minimum fee.
    fn tx(from: u8, nonce: u64, amount: u64, tip: u64) -> SignedTransaction {
        let k = key(from);
        let make = |fee: u64| {
            let t = Transaction {
                chain_id: CHAIN,
                sender: k.address(),
                nonce,
                fee,
                kind: TxKind::Transfer { to: key(99).address(), amount, memo: vec![] },
            };
            let id = t.id().unwrap();
            SignedTransaction { tx: t, signatures: vec![KeySignature::ed25519(0, k.public_key(), k.sign(&id))] }
        };
        let fee = minimum_fee(encode(&make(0)).unwrap().len());
        make(fee + tip)
    }

    #[test]
    fn admission_rules() {
        let v = view(&[(1, 1_000_000, 5)]);
        let mut pool = Mempool::new(MempoolConfig::new(CHAIN));
        let (id, _) = pool.insert(tx(1, 5, 10, 0), &v).unwrap();
        assert!(pool.contains(&id));
        assert_eq!(pool.insert(tx(1, 5, 10, 0), &v), Err(MempoolError::Duplicate));
        assert_eq!(pool.insert(tx(1, 4, 10, 0), &v), Err(MempoolError::StaleNonce));
        assert_eq!(pool.insert(tx(1, 5 + 65, 10, 0), &v), Err(MempoolError::NonceGap));
        assert_eq!(pool.insert(tx(1, 6, 1_000_000, 0), &v), Err(MempoolError::InsufficientFunds));
        let mut wrong_chain = tx(1, 6, 10, 0);
        wrong_chain.tx.chain_id = 1;
        assert_eq!(pool.insert(wrong_chain, &v), Err(MempoolError::Invalid(TxError::WrongChain)));
        let mut strict = MempoolConfig::new(CHAIN);
        strict.min_fee_per_byte = 11;
        assert_eq!(Mempool::new(strict).insert(tx(1, 5, 10, 0), &v), Err(MempoolError::BelowRelayFee));
    }

    #[test]
    fn replace_by_fee_needs_ten_percent() {
        let v = view(&[(1, 10_000_000, 0)]);
        let mut pool = Mempool::new(MempoolConfig::new(CHAIN));
        let first = tx(1, 0, 10, 0);
        let base = first.tx.fee;
        let (old, _) = pool.insert(first, &v).unwrap();
        // tx() adds the tip to the minimum fee, which is the same for both.
        let nine = base * 9 / 100;
        assert_eq!(pool.insert(tx(1, 0, 11, nine), &v), Err(MempoolError::Underpriced));
        let ten = base / 10 + 1;
        let (new, removed) = pool.insert(tx(1, 0, 12, ten), &v).unwrap();
        assert_eq!(removed, vec![old]);
        assert!(pool.contains(&new) && !pool.contains(&old));
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn templates_follow_fee_rate_and_nonce_order() {
        let v = view(&[(1, 10_000_000, 0), (2, 10_000_000, 3)]);
        let mut pool = Mempool::new(MempoolConfig::new(CHAIN));
        pool.insert(tx(1, 0, 1, 0), &v).unwrap();
        pool.insert(tx(1, 1, 1, 50_000), &v).unwrap(); // high rate but must wait for nonce 0
        pool.insert(tx(2, 3, 1, 10_000), &v).unwrap();
        pool.insert(tx(2, 5, 1, 90_000), &v).unwrap(); // gap: nonce 4 missing, never selected
        let order: Vec<(u8, u64)> = pool
            .select(&v, usize::MAX)
            .iter()
            .map(|s| (if s.tx.sender == key(1).address() { 1 } else { 2 }, s.tx.nonce))
            .collect();
        assert_eq!(order, vec![(2, 3), (1, 0), (1, 1)]);
        let one = encoded_len(&tx(1, 0, 1, 0)).unwrap();
        assert_eq!(pool.select(&v, one).len(), 1, "byte budget");
    }

    #[test]
    fn eviction_drops_lowest_rate_and_its_descendants() {
        let v = view(&[(1, 10_000_000, 0), (2, 10_000_000, 0)]);
        let size = encoded_len(&tx(1, 0, 1, 0)).unwrap();
        let mut cfg = MempoolConfig::new(CHAIN);
        cfg.max_bytes = size * 3;
        let mut pool = Mempool::new(cfg);
        pool.insert(tx(1, 0, 1, 0), &v).unwrap();
        pool.insert(tx(1, 1, 1, 100_000), &v).unwrap();
        pool.insert(tx(2, 0, 1, 5_000), &v).unwrap();
        // A fourth transaction pushes out sender 1's nonce 0 and therefore its nonce 1.
        let (_, removed) = pool.insert(tx(2, 1, 1, 6_000), &v).unwrap();
        assert_eq!(removed.len(), 2);
        assert_eq!(pool.len(), 2);
        assert!(pool.bytes() <= cfg.max_bytes);
        // With the pool full again, a newcomer paying less than everything pooled is refused.
        pool.insert(tx(1, 0, 1, 1_000), &v).unwrap();
        assert_eq!(pool.insert(tx(1, 1, 1, 0), &v), Err(MempoolError::Full));
        assert_eq!(pool.len(), 3);
    }

    #[test]
    fn blocks_clear_included_and_stale_transactions() {
        let mut v = view(&[(1, 10_000_000, 0)]);
        let mut pool = Mempool::new(MempoolConfig::new(CHAIN));
        let a = tx(1, 0, 1, 0);
        let b = tx(1, 1, 1, 0);
        let c = tx(1, 2, 1, 0);
        for t in [a.clone(), b.clone(), c] {
            pool.insert(t, &v).unwrap();
        }
        // The block included a; another node's block already used nonce 1 too.
        v.0.get_mut(&key(1).address()).unwrap().nonce = 2;
        let removed = pool.on_block(&[a], &v);
        assert_eq!(removed.len(), 2);
        assert_eq!(pool.len(), 1);
        pool.readd(vec![b], &v);
        assert_eq!(pool.len(), 1, "stale transactions are not re-added");
    }
}
