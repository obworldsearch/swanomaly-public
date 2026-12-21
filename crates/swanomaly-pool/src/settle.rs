//! Booking what the chain credited to the pool address.
//!
//! The pool never trusts its own idea of what it earned: it reads the chain. For every block above its cursor (and below the tip, so the
//! round of a block is closed) it looks at the block through the node:
//!
//! * the pool address is the miner of the block: the winner reward is in the credit, split by the pool shares of that block's round;
//! * the block pays the pool's paid shares of the previous round (`share_payouts` whose miner is the pool): that pay is in the credit,
//!   split by the pool shares of the previous round;
//! * the credit is the change of the pool balance in that block (`GetBalanceAt`), with the pool's own transfers and the transfers other
//!   accounts made to it taken out (read from the block body). When one block holds both a winner reward and share pay, the winner reward
//!   is computed with the consensus formulas of the emission schedule and the rest is the share pay; a credit that does not reconcile is
//!   booked as unattributed and stays with the pool.
//!
//! A credit is owed to the workers as soon as it is booked and is paid only when it has matured, 720 blocks after its block (ADR 0087).
//! Before maturity, a reorganisation that removes the block voids the booking.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail};
use swanomaly_consensus::emission::{Ramp, allocate, subsidy_at};
use swanomaly_primitives::block::Block;
use swanomaly_primitives::params::REWARD_MATURITY_BLOCKS;
use swanomaly_primitives::state::TokenomicsParams;
use swanomaly_primitives::transaction::TxKind;
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;
use tonic::transport::Channel;

use crate::ledger::{Entry, Ledger, ShareBook};
use crate::split::{BlockObservation, Fee, settle_block};

/// A channel to the node.
pub type Upstream = NodeClient<Channel>;

/// Runs a call, waiting and trying again while the node's per-IP rate limit refuses it (it slows the pool down, never stops it).
pub async fn retry<T, Fut>(mut call: impl FnMut() -> Fut) -> Result<T, tonic::Status>
where
    Fut: std::future::Future<Output = Result<tonic::Response<T>, tonic::Status>>,
{
    let mut waits = 0u32;
    loop {
        match call().await {
            Err(s) if s.code() == tonic::Code::ResourceExhausted && waits < 600 => {
                waits += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            other => return other.map(tonic::Response::into_inner),
        }
    }
}

/// Rounds kept in memory behind the cursor: a reorganisation before maturity (720 blocks) reads old rounds again.
pub const SHARE_RETENTION: u64 = REWARD_MATURITY_BLOCKS + 2;

/// What a booking run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    /// The tip the run saw.
    pub tip: u64,
    /// Blocks looked at.
    pub blocks: u64,
    /// Cygnets booked from the chain.
    pub credited: u64,
    /// Bookings voided by a reorganisation.
    pub voided: u64,
}

/// The pool's reader of the chain and keeper of the books.
pub struct Settler {
    /// The node.
    pub upstream: Upstream,
    /// The data directory.
    pub ledger: Ledger,
    /// The pool shares of the rounds, shared with the server.
    pub shares: Arc<Mutex<ShareBook>>,
    /// The pool address.
    pub pool: Address,
    /// The network of the pool.
    pub network: Network,
    /// The fee.
    pub fee: Fee,
    /// Where to start when the books have no cursor yet; the tip when `None` (rewards before the pool ran are not its workers').
    pub start_height: Option<u64>,
    /// Heights of booked credits found on the chain at least `REWARD_MATURITY_BLOCKS` after their block: they are not looked at again by this
    /// process (review 2026-12-19, P-5). Start it empty (`Default::default()`).
    pub final_heights: Mutex<std::collections::BTreeSet<u64>>,
}

/// Cygnets the pool address sent and received through transactions of a block, and the fees of the block.
#[must_use]
pub fn transfer_effects(block: &Block, pool: &Address) -> (u128, u128, u64) {
    let (mut out, mut inn, mut fees) = (0u128, 0u128, 0u64);
    for stx in &block.body.transactions {
        let tx = &stx.tx;
        fees = fees.saturating_add(tx.fee);
        if tx.sender == *pool {
            out += u128::from(tx.fee);
            match &tx.kind {
                TxKind::Transfer { amount, .. } | TxKind::SponsorTable { amount, .. } => {
                    out += u128::from(*amount);
                }
                _ => {}
            }
        }
        if let TxKind::Transfer { to, amount, .. } = &tx.kind
            && to == pool
            && tx.sender != *pool
        {
            inn += u128::from(*amount);
        }
    }
    (out, inn, fees)
}

/// The winner reward of block `height` by the consensus formulas of the emission schedule, with the brief's genesis parameters of the
/// network. Used only to split a credit that holds a winner reward and share pay together.
#[must_use]
pub fn expected_winner(network: Network, height: u64, fees: u64) -> u64 {
    let params = TokenomicsParams::brief_defaults(network);
    allocate(&params, height, subsidy_at(Ramp::of(&params), height), fees).winner
}

impl Settler {
    async fn balance_at(&self, height: u64) -> anyhow::Result<u64> {
        let node = self.upstream.clone();
        let address = self.pool.encode(self.network)?;
        match retry(|| {
            let mut node = node.clone();
            let req = pb::BalanceAtRequest { address: address.clone(), height };
            async move { node.get_balance_at(req).await }
        })
        .await
        {
            Ok(r) => Ok(r.balance),
            Err(s) if s.code() == tonic::Code::NotFound => bail!(
                "the node no longer keeps the balance history at height {height}: the pool was down too long. \
                 Start it again with --start-height past that height (rewards before it are not booked)"
            ),
            Err(s) => Err(s).context("get_balance_at"),
        }
    }

    async fn header_hash(&self, height: u64) -> anyhow::Result<Option<String>> {
        let node = self.upstream.clone();
        match retry(|| {
            let mut node = node.clone();
            let req = pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) };
            async move { node.get_header(req).await }
        })
        .await
        {
            Ok(r) => Ok(Some(hex::encode(r.hash))),
            Err(s) if s.code() == tonic::Code::NotFound => Ok(None),
            Err(s) => Err(s).context("get_header"),
        }
    }

    async fn parent_hash(&self, height: u64) -> anyhow::Result<String> {
        let node = self.upstream.clone();
        let reply = retry(|| {
            let mut node = node.clone();
            let req = pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) };
            async move { node.get_header(req).await }
        })
        .await
        .with_context(|| format!("get_header {height}"))?;
        Ok(hex::encode(reply.header.context("header missing")?.prev_hash))
    }

    /// Books one block; the entries are empty when the block paid the pool nothing.
    async fn book_block(&self, height: u64) -> anyhow::Result<Vec<Entry>> {
        let node = self.upstream.clone();
        let reply = retry(|| {
            let mut node = node.clone();
            let req = pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) };
            async move { node.get_block(req).await }
        })
        .await
        .with_context(|| format!("get_block {height}"))?;
        let block: Block = borsh::from_slice(&reply.raw).context("the node sent a block that does not decode")?;
        let winner_is_pool = block.header.miner == self.pool;
        let pool_leaves = u32::try_from(block.body.share_payouts.iter().filter(|l| l.miner() == self.pool).count())
            .unwrap_or(u32::MAX);
        if !winner_is_pool && pool_leaves == 0 {
            return Ok(Vec::new());
        }
        let after = self.balance_at(height).await?;
        let before = self.balance_at(height.saturating_sub(1)).await?;
        let (out, inn, fees) = transfer_effects(&block, &self.pool);
        let credit = (i128::from(after) + i128::try_from(out)?) - (i128::from(before) + i128::try_from(inn)?);
        let credit = u64::try_from(credit).unwrap_or_else(|_| {
                tracing::error!(height, credit = %credit, "the pool balance went down in a block that paid it: not booking it, look at the books");
            0
        });
        let hash = hex::encode(reply.hash);
        let winner_round = (height, hex::encode(block.header.prev_hash));
        let share_round = if pool_leaves > 0 {
            (height - 1, self.parent_hash(height - 1).await?)
        } else {
            (height.saturating_sub(1), String::new())
        };
        let obs = BlockObservation {
            height,
            hash,
            winner_is_pool,
            pool_leaves,
            credit,
            winner_expected: (winner_is_pool && pool_leaves > 0).then(|| expected_winner(self.network, height, fees)),
            winner_round,
            share_round,
        };
        let book = self.shares.lock().map_err(|_| anyhow::anyhow!("share book lock poisoned"))?;
        let booked = settle_block(&obs, self.fee, &|round| book.counts(round));
        drop(book);
        for s in &booked {
            tracing::info!(
                height,
                kind = ?s.kind,
                round = s.round,
                amount = s.amount,
                fee = s.fee,
                remainder = s.remainder,
                workers = s.parts.len(),
                "credit booked (matures at height {})",
                height + REWARD_MATURITY_BLOCKS
            );
            if s.remainder > 0 {
                tracing::info!(height, remainder = s.remainder, "rounding remainder stays with the pool");
            }
            if s.kind == crate::ledger::Kind::Unattributed {
                tracing::warn!(
                    height,
                    amount = s.amount,
                    "credit could not be attributed to workers (no pool share known for its round, or it does not reconcile with the block): it stays with the pool"
                );
            }
        }
        Ok(booked.into_iter().map(Entry::Settled).collect())
    }

    /// One pass: check the unmatured bookings against the chain, then book every new block below the tip.
    pub async fn run_once(&self) -> anyhow::Result<Report> {
        let node = self.upstream.clone();
        let info = retry(|| {
            let mut node = node.clone();
            async move { node.get_network_info(pb::Empty {}).await }
        })
        .await
        .context("get_network_info")?;
        let tip = info.height;
        let journal = self.ledger.money()?;
        let mut report = Report { tip, ..Report::default() };

        // A reorganisation before maturity removes the block that credited the pool: its booking is void and its height is read again.
        let books = self.ledger.books()?;
        let mut checked: BTreeMap<u64, Option<String>> = BTreeMap::new();
        let mut voids: Vec<Entry> = Vec::new();
        let mut rewind: Option<u64> = None;
        // Every booking is checked until it has been seen on the chain once it is mature. Checking only the young ones left a credit booked for a block
        // that a reorganisation removed while the pool was down for longer than the maturity (review 2026-12-19, P-5): its workers' balances were then
        // paid from funds the chain never credited. A restart checks them all once.
        let final_now: std::collections::BTreeSet<u64> =
            self.final_heights.lock().map_err(|_| anyhow::anyhow!("final heights lock poisoned"))?.clone();
        for s in books
            .settled
            .iter()
            .filter(|s| s.height.saturating_add(REWARD_MATURITY_BLOCKS) > tip || !final_now.contains(&s.height))
        {
            let canonical = if let Some(c) = checked.get(&s.height) {
                c.clone()
            } else {
                let c = self.header_hash(s.height).await?;
                checked.insert(s.height, c.clone());
                c
            };
            if canonical.as_deref() == Some(s.hash.as_str()) {
                if s.height.saturating_add(REWARD_MATURITY_BLOCKS) <= tip {
                    self.final_heights.lock().map_err(|_| anyhow::anyhow!("final heights lock poisoned"))?.insert(s.height);
                }
            } else {
                tracing::warn!(
                    height = s.height,
                    "a booked block left the chain in a reorganisation: its credit is void"
                );
                let void = Entry::Void { height: s.height, hash: s.hash.clone() };
                if !voids.contains(&void) {
                    voids.push(void);
                    report.voided += 1;
                }
                rewind = Some(rewind.map_or(s.height, |r| r.min(s.height)));
            }
        }
        if let Some(r) = rewind {
            voids.push(Entry::Cursor { height: r.saturating_sub(1) });
            journal.append(&voids, true)?;
        }

        let mut cursor = if let Some(c) = self.ledger.books()?.cursor {
            c
        } else {
            let c = self.start_height.unwrap_or(tip).min(tip);
            journal.append(&[Entry::Cursor { height: c }], true)?;
            c
        };
        // One block of lag: the round of block h closes when block h exists, and the share pay of block h concerns round h - 1.
        let limit = tip.saturating_sub(1);
        let mut written = cursor;
        while cursor < limit {
            let height = cursor + 1;
            let mut entries = self.book_block(height).await?;
            if !entries.is_empty() {
                report.credited +=
                    entries.iter().map(|e| if let Entry::Settled(s) = e { s.amount } else { 0 }).sum::<u64>();
                // A booked credit is on disk, with the cursor, before the next block is read.
                entries.push(Entry::Cursor { height });
                journal.append(&entries, true)?;
                written = height;
            }
            self.shares
                .lock()
                .map_err(|_| anyhow::anyhow!("share book lock poisoned"))?
                .prune_before(height.saturating_sub(SHARE_RETENTION));
            cursor = height;
            report.blocks += 1;
        }
        // Blocks that paid the pool nothing only move the cursor, once per run: a crash reads them again, which books nothing.
        if written < cursor {
            journal.append(&[Entry::Cursor { height: cursor }], true)?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_primitives::block::{BlockBody, BlockHeader};
    use swanomaly_primitives::transaction::{SignedTransaction, Transaction};

    fn addr(n: u8) -> Address {
        Address::from_ed25519_public_key(&[n; 32])
    }

    fn tx(sender: Address, fee: u64, kind: TxKind) -> SignedTransaction {
        SignedTransaction { tx: Transaction { chain_id: 3, sender, nonce: 0, fee, kind }, signatures: vec![] }
    }

    fn block(txs: Vec<SignedTransaction>) -> Block {
        let template = swanomaly_primitives::block::Template {
            version: 1,
            chain_id: 3,
            height: 5,
            prev_hash: [0; 32],
            timestamp: 0,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 0,
            rarity_bits: 0,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: addr(1),
        };
        let header: BlockHeader = template.into_header([0; 32], [0; 32]);
        Block { header, body: BlockBody { transactions: txs, share_payouts: vec![] } }
    }

    #[test]
    fn the_pools_own_transfers_and_transfers_to_it_are_taken_out_of_the_credit() {
        let (pool, worker, stranger) = (addr(1), addr(2), addr(3));
        let b = block(vec![
            tx(pool, 10, TxKind::Transfer { to: worker, amount: 500, memo: vec![] }),
            tx(stranger, 7, TxKind::Transfer { to: pool, amount: 90, memo: vec![] }),
            tx(stranger, 3, TxKind::Transfer { to: worker, amount: 1, memo: vec![] }),
            tx(pool, 4, TxKind::SponsorTable { table_id: 1, amount: 20, duration_blocks: 720 }),
        ]);
        let (out, inn, fees) = transfer_effects(&b, &pool);
        assert_eq!(out, 10 + 500 + 4 + 20);
        assert_eq!(inn, 90);
        assert_eq!(fees, 10 + 7 + 3 + 4);
    }

    #[test]
    fn the_expected_winner_reward_follows_the_emission_formulas() {
        // Devnet: no ramp, subsidy 10 SWNM, Development Fund 10 % in the launch fund, miner portion 90 %, winner 30 % of it: 2.70 SWNM.
        let params = TokenomicsParams::brief_defaults(Network::Devnet);
        let b = subsidy_at(Ramp::of(&params), 5);
        let a = allocate(&params, 5, b, 0);
        assert_eq!(expected_winner(Network::Devnet, 5, 0), a.winner);
        assert!(a.winner > 0 && a.winner < b);
        // Half of the fees go to the winner.
        assert_eq!(expected_winner(Network::Devnet, 5, 1_000), a.winner + 500);
    }
}
