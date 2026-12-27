//! The share pool each block paid, rebuilt from the indexer's blocks, so that an address's rewards are the amounts the chain
//! credited.
//!
//! The pool that pays the shares of block h is not the part of block h − 1 alone. What a round did not pay (the whole pool when it
//! had no paid share, the slots not filled and the rounding remainder, ADR 0140 and 0168) is carried into the next one, and a
//! sponsorship releases into it (ADR 0017). All of it follows from public block data, so the pools are rebuilt block by block, the
//! way `swanomaly-state` computes them. The scan keeps one row per height, extends for at most [`BUDGET`] per call, and steps back
//! to the last common block after a reorganisation.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swanomaly_consensus::emission::{allocate, mined_through_on, round_payout, subsidy_on};
use swanomaly_indexer::{IndexError, Indexed, Store};
use swanomaly_primitives::params::{BPS_DENOMINATOR, SPONSOR_BURN_BPS};

use crate::{Api, default_params};

/// The longest one call extends the scan.
pub const BUDGET: Duration = Duration::from_millis(1_500);
/// How often the background follower brings the scan to the tip.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);

/// A running sponsorship, as far as the pools are concerned.
#[derive(Debug, Clone, Copy)]
struct Campaign {
    table_id: u32,
    /// First block of the campaign.
    start: u64,
    /// The block after its last one.
    end: u64,
    /// Cygnets not yet released.
    remaining: u64,
}

/// The scan after one block.
#[derive(Debug, Clone)]
struct Row {
    hash: String,
    /// The pool the shares of this block were paid from.
    paid_from: u64,
    /// The pool the next block pays.
    next: u64,
    campaigns: Arc<[Campaign]>,
}

#[derive(Debug, Default)]
struct Scan {
    /// One row per scanned height, from 0.
    rows: Vec<Row>,
}

impl Scan {
    fn absorb(&mut self, chain_id: u32, x: &Indexed) -> Result<(), IndexError> {
        let h = x.block.height;
        let (pool, mut campaigns) = self.rows.last().map_or((0, Vec::new()), |r| (r.next, r.campaigns.to_vec()));
        let mut next = 0u64;
        // The genesis block allocates nothing and carries no transaction.
        if h > 0 {
            for t in x.txs.iter().filter(|t| t.kind == "sponsor_table") {
                let (Some(table_id), Some(amount), Some(duration)) = (t.table_id, t.amount, t.duration_blocks) else {
                    return Err(IndexError::Store(format!("block {h}: a sponsorship without its terms, index again")));
                };
                let burned = u128::from(amount) * u128::from(SPONSOR_BURN_BPS) / u128::from(BPS_DENOMINATOR);
                let remaining = amount.saturating_sub(u64::try_from(burned).unwrap_or(amount));
                campaigns.push(Campaign { table_id, start: h + 1, end: h + 1 + u64::from(duration), remaining });
            }
            let carry = round_payout(pool, u16::try_from(x.shares.len()).ok()).carry;
            let subsidy = subsidy_on(chain_id, h, mined_through_on(chain_id, h - 1));
            next = allocate(&default_params(chain_id), h, subsidy, 0).round_pool.saturating_add(carry);
            for c in &mut campaigns {
                // A block drawn on the sponsored table releases one share per block left in the window.
                if c.table_id == x.block.table_id && h >= c.start && h < c.end {
                    let left = u128::from(c.end - h);
                    let keep = u64::try_from(u128::from(c.remaining) * (left - 1) / left).unwrap_or(c.remaining);
                    next = next.saturating_add(c.remaining - keep);
                    c.remaining = keep;
                }
                // At its last block a campaign hands over what it still holds, whichever table was drawn.
                if c.end == h + 1 {
                    next = next.saturating_add(c.remaining);
                }
            }
            campaigns.retain(|c| c.end > h + 1);
        }
        self.rows.push(Row { hash: x.block.hash.clone(), paid_from: pool, next, campaigns: campaigns.into() });
        Ok(())
    }

    /// Extends the scan to `to` (or as far as the budget allows).
    fn advance(&mut self, store: &dyn Store, chain_id: u32, to: u64, budget: Duration) -> Result<(), IndexError> {
        let started = Instant::now();
        // A reorganisation: drop the rows of blocks the store no longer holds.
        while let Some(last) = self.rows.last() {
            let height = u64::try_from(self.rows.len() - 1).unwrap_or(u64::MAX);
            if store.hash_at(height)?.as_deref() == Some(last.hash.as_str()) {
                break;
            }
            self.rows.pop();
        }
        loop {
            let next = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
            if next > to || started.elapsed() >= budget {
                return Ok(());
            }
            let Some(x) = store.block(next)? else { return Ok(()) };
            if self.rows.last().is_some_and(|r| r.hash != x.block.prev_hash) {
                // The chain moved under the scan.
                self.rows.pop();
                continue;
            }
            self.absorb(chain_id, &x)?;
        }
    }
}

/// The pools of the chain, shared by the requests.
#[derive(Debug, Clone, Default)]
pub struct SharePools(Arc<Mutex<Scan>>);

impl SharePools {
    /// The pool the shares of each of `heights` were paid from, in the same order; `None` while the scan has not reached them all.
    ///
    /// # Errors
    /// The store fails, or holds a sponsorship without its terms.
    pub fn paid_from(&self, store: &dyn Store, chain_id: u32, heights: &[u64]) -> Result<Option<Vec<u64>>, IndexError> {
        let Some(&top) = heights.iter().max() else { return Ok(Some(Vec::new())) };
        let mut scan = self.0.lock().map_err(|_| IndexError::Store("lock".into()))?;
        scan.advance(store, chain_id, top, BUDGET)?;
        Ok(heights
            .iter()
            .map(|h| usize::try_from(*h).ok().and_then(|i| scan.rows.get(i)).map(|r| r.paid_from))
            .collect())
    }
}

/// Keeps the scan at the tip, so that a rewards request seldom has to wait for it.
pub(crate) fn spawn_follower(api: Arc<Api>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(FOLLOW_EVERY).await;
            let Ok(network) = api.node.network().await else { continue };
            let pools = api.share_pools.clone();
            let _ = api
                .blocking(move |s| {
                    let tip = s.tip()?.map_or(0, |(h, _)| h);
                    pools.paid_from(s, network.chain_id, &[tip])
                })
                .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use swanomaly_indexer::{BlockRow, MemoryStore, ShareRow, TxRow};
    use swanomaly_primitives::Network;

    use super::*;

    /// The devnet pays the full subsidy from block 1: the share part of every block is this part of 90% of 10 SWNM.
    const PART: u64 = 900_000_000 * swanomaly_primitives::params::ROUND_POOL_BPS_OF_M / 10_000;
    /// What a listed share takes: the pool over this many places (ADR 0177).
    const SLOTS: u64 = swanomaly_primitives::params::SHARE_POOL_SLOTS;

    fn sponsor(height: u64, position: u32, table_id: u32, amount: u64, duration: u32) -> TxRow {
        TxRow {
            id: format!("s{height}-{position}"),
            height,
            position,
            sender: "dswnm1sponsor".into(),
            nonce: u64::from(position),
            fee: 10,
            kind: "sponsor_table".into(),
            recipient: None,
            amount: Some(amount),
            table_id: Some(table_id),
            memo: None,
            duration_blocks: Some(duration),
        }
    }

    fn block(height: u64, hash: &str, prev: &str, table_id: u32, shares: u32, txs: Vec<TxRow>) -> Indexed {
        Indexed {
            block: BlockRow {
                height,
                hash: hash.into(),
                prev_hash: prev.into(),
                timestamp: 1_800_000_000 + height,
                table_id,
                table_version: 1,
                difficulty_bits: 0,
                rarity_bits: 0,
                miner: "dswnm1miner".into(),
                trace_digest: String::new(),
                nonce: String::new(),
                tx_count: u32::try_from(txs.len()).unwrap(),
                share_count: shares,
            },
            txs,
            shares: (0..shares)
                .map(|position| ShareRow { height, position, miner: "dswnm1sharer".into(), commitment: String::new() })
                .collect(),
        }
    }

    fn pools(store: &MemoryStore, scan: &SharePools, heights: &[u64]) -> Vec<u64> {
        scan.paid_from(store, Network::Devnet.chain_id(), heights).unwrap().unwrap()
    }

    #[test]
    fn unpaid_pools_and_sponsorships_are_carried_into_later_blocks() {
        let store = MemoryStore::default();
        // Block 1 opens two campaigns: 14.4 SWNM to the pool over 720 blocks of table 1011, and 50 cygnets over 2 blocks of a table
        // that is never drawn.
        let campaigns = vec![sponsor(1, 0, 1011, 2_880_000_000, 720), sponsor(1, 1, 9999, 100, 2)];
        store.append(&block(0, "h0", "", 1011, 0, vec![])).unwrap();
        store.append(&block(1, "h1", "h0", 1011, 0, campaigns)).unwrap();
        store.append(&block(2, "h2", "h1", 1003, 0, vec![])).unwrap();
        store.append(&block(3, "h3", "h2", 1011, 3, vec![])).unwrap();
        store.append(&block(4, "h4", "h3", 1011, 1, vec![])).unwrap();
        let scan = SharePools::default();
        // Block 2 has no share and draws another table: round 1's pool is carried whole, nothing is released.
        // Block 3 pays three shares one place each, releases 1/719 of the first campaign and ends the second.
        let after_3 = PART + (2 * PART - 3 * (2 * PART / SLOTS)) + 2_002_782 + 50;
        assert_eq!(pools(&store, &scan, &[4, 2, 3, 1]), vec![after_3, PART, 2 * PART, 0]);
        // Not scanned yet, and nothing to scan.
        assert_eq!(scan.paid_from(&store, Network::Devnet.chain_id(), &[9]).unwrap(), None);
        assert_eq!(scan.paid_from(&store, Network::Devnet.chain_id(), &[]).unwrap(), Some(vec![]));
    }

    #[test]
    fn a_reorganisation_steps_back_to_the_common_block() {
        let store = MemoryStore::default();
        store.append(&block(0, "h0", "", 1011, 0, vec![])).unwrap();
        store.append(&block(1, "h1", "h0", 1011, 0, vec![])).unwrap();
        store.append(&block(2, "h2", "h1", 1011, 0, vec![])).unwrap();
        store.append(&block(3, "h3", "h2", 1011, 0, vec![])).unwrap();
        let scan = SharePools::default();
        assert_eq!(pools(&store, &scan, &[3]), vec![2 * PART]);
        // The new branch pays a share in block 2.
        store.rollback_to(1).unwrap();
        store.append(&block(2, "x2", "h1", 1011, 1, vec![])).unwrap();
        store.append(&block(3, "x3", "x2", 1011, 0, vec![])).unwrap();
        assert_eq!(pools(&store, &scan, &[2, 3]), vec![PART, PART + PART - PART / SLOTS]);
    }

    #[test]
    fn a_sponsorship_without_its_terms_gives_no_number() {
        let store = MemoryStore::default();
        let mut tx = sponsor(1, 0, 1011, 100, 720);
        tx.duration_blocks = None;
        store.append(&block(0, "h0", "", 1011, 0, vec![])).unwrap();
        store.append(&block(1, "h1", "h0", 1011, 0, vec![tx])).unwrap();
        assert!(SharePools::default().paid_from(&store, Network::Devnet.chain_id(), &[1]).is_err());
    }
}
