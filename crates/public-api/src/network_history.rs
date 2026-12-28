//! How many distinct addresses the chain has shown, and how that number grew (explorer Network page and overview).
//!
//! The count is exact: it is built block by block from the indexer's store with the same four sets as
//! [`Store::address_count`] (the winner of every mined block, the paid share holders, the senders and the recipients), so
//! at the same tip the two numbers are equal. Nothing here is estimated or sampled. An address is a payout or account
//! string a block or a transaction named: one person can use several, so this is never a count of people or of funds
//! holders.
//!
//! The history is read once and then extended: the scan keeps one running row per height (a few counters) and the set of
//! addresses with the roles each one has played. A request extends the scan for at most [`BUDGET`], so the first request
//! on a long chain answers with `complete: false` and the height it reached, and the next ones go further. A
//! reorganisation (the hash of the last scanned block is no longer the store's) restarts the scan from the genesis block.
//!
//! Roles overlap: an address that won a block and holds a share counts in both. `born` splits the addresses by the first
//! role they were seen in, in the order miner, share holder, sender, recipient (inside one block), so the four numbers of
//! a bucket add up to the addresses that bucket revealed.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use swanomaly_indexer::{IndexError, Indexed, Store};

use crate::{Api, ApiError, Reply};

/// The longest one request extends the scan.
const BUDGET: Duration = Duration::from_millis(1_500);
/// Blocks of the "last window" figure: the span the AI scoring window uses.
pub const WINDOW_BLOCKS: u64 = 720;
/// Seconds of the "last day" figure, counted back from the tip block's own timestamp.
pub const DAY_SECONDS: u64 = 86_400;
/// Latest first sightings kept and served.
const LATEST: usize = 12;
/// Points of the series when the request does not say.
const DEFAULT_POINTS: usize = 120;
/// Fewest and most points of the series.
const POINTS: std::ops::RangeInclusive<usize> = 8..=240;

const MINER: usize = 0;
const SHARE: usize = 1;
const SENDER: usize = 2;
const RECIPIENT: usize = 3;
const ROLE_NAMES: [&str; 4] = ["miner", "share_holder", "sender", "recipient"];

/// Running totals through one height.
#[derive(Debug, Clone, Copy, Default)]
struct Cum {
    timestamp: u64,
    /// Distinct addresses seen through this height.
    total: u32,
    /// Distinct addresses seen in each role (miner, share holder, sender, recipient).
    roles: [u32; 4],
    /// Addresses first seen in each role.
    born: [u32; 4],
}

/// An address seen for the first time.
#[derive(Debug, Clone)]
struct Sighting {
    address: String,
    height: u64,
    timestamp: u64,
    role: usize,
}

#[derive(Default)]
struct Scan {
    /// The roles each address has played so far (bit per role).
    seen: HashMap<Arc<str>, u8>,
    /// Every address in the order it appeared, with the block that first named it.
    order: Vec<(Arc<str>, u64)>,
    /// One row per scanned height, from 0.
    rows: Vec<Cum>,
    /// Hash of the last scanned block.
    last_hash: Option<String>,
    /// Latest first sightings, oldest first.
    recent: VecDeque<Sighting>,
}

impl Scan {
    fn reset(&mut self) {
        *self = Scan::default();
    }

    fn touch(&mut self, cum: &mut Cum, address: &str, role: usize, height: u64) {
        let bit = 1u8 << role;
        if let Some(mask) = self.seen.get_mut(address) {
            if *mask & bit == 0 {
                *mask |= bit;
                cum.roles[role] += 1;
            }
            return;
        }
        let name: Arc<str> = address.into();
        self.seen.insert(Arc::clone(&name), bit);
        self.order.push((name, height));
        cum.total += 1;
        cum.roles[role] += 1;
        cum.born[role] += 1;
        if self.recent.len() == LATEST {
            self.recent.pop_front();
        }
        self.recent.push_back(Sighting { address: address.to_owned(), height, timestamp: cum.timestamp, role });
    }

    fn absorb(&mut self, x: &Indexed) {
        let mut cum = self.rows.last().copied().unwrap_or_default();
        cum.timestamp = x.block.timestamp;
        let h = x.block.height;
        // The genesis block is not mined: its winner field is a constant, not an address that acted.
        if h > 0 {
            self.touch(&mut cum, &x.block.miner, MINER, h);
        }
        for s in &x.shares {
            self.touch(&mut cum, &s.miner, SHARE, h);
        }
        for t in &x.txs {
            self.touch(&mut cum, &t.sender, SENDER, h);
            if let Some(r) = &t.recipient {
                self.touch(&mut cum, r, RECIPIENT, h);
            }
        }
        self.rows.push(cum);
        self.last_hash = Some(x.block.hash.clone());
    }

    /// Extends the scan to `tip` (or as far as the budget allows). Restarts when the chain under it was replaced.
    fn advance(&mut self, store: &dyn Store, tip: u64, budget: Duration) -> Result<(), IndexError> {
        let started = Instant::now();
        if let (Some(hash), Some(last)) = (&self.last_hash, self.rows.len().checked_sub(1)) {
            let last = u64::try_from(last).unwrap_or(0);
            if store.hash_at(last)?.as_deref() != Some(hash.as_str()) {
                self.reset();
            }
        }
        loop {
            let next = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
            if next > tip || started.elapsed() >= budget {
                return Ok(());
            }
            let Some(x) = store.block(next)? else { return Ok(()) };
            if next > 0 && self.last_hash.as_deref() != Some(x.block.prev_hash.as_str()) {
                // The chain moved under the scan: start again from the genesis block.
                self.reset();
                continue;
            }
            self.absorb(&x);
        }
    }
}

/// Distinct addresses by role. The roles overlap: an address can be in several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Roles {
    /// Addresses named as the winner of a mined block.
    pub miners: u32,
    /// Addresses that held a paid share.
    pub share_holders: u32,
    /// Addresses that sent a transaction.
    pub senders: u32,
    /// Addresses a transaction named as its recipient.
    pub recipients: u32,
}

impl Roles {
    fn of(a: [u32; 4]) -> Roles {
        Roles { miners: a[MINER], share_holders: a[SHARE], senders: a[SENDER], recipients: a[RECIPIENT] }
    }
}

/// One bucket of the series: the blocks up to and including `height`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryPoint {
    /// Last block of the bucket.
    pub height: u64,
    /// Its timestamp (unix seconds).
    pub timestamp: u64,
    /// Distinct addresses seen through this block.
    pub total: u32,
    /// Distinct addresses seen through this block, by role (overlapping).
    pub roles: Roles,
    /// Addresses first seen in this bucket.
    pub new: u32,
    /// Those addresses by the first role they were seen in (they add up to `new`).
    pub born: Roles,
}

/// New addresses over a span of blocks ending at the tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Span {
    /// Blocks in the span.
    pub blocks: u64,
    /// Seconds from the block before the span to the tip block.
    pub seconds: u64,
    /// Addresses first seen inside the span.
    pub new: u32,
}

/// An address and the block that revealed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstSeen {
    /// The address.
    pub address: String,
    /// The block that first named it.
    pub height: u64,
    /// That block's timestamp.
    pub timestamp: u64,
    /// The role it was first seen in: `miner`, `share_holder`, `sender` or `recipient`.
    pub role: &'static str,
}

/// The growth of the addresses the chain has shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkHistory {
    /// Last block the figures include.
    pub height: u64,
    /// The store's tip when this was built.
    pub tip: u64,
    /// True when the scan has reached the tip. Otherwise the figures are exact through `height` only.
    pub complete: bool,
    /// Timestamp of the last scanned block.
    pub timestamp: u64,
    /// Distinct addresses seen through `height`: equal to `addresses_seen` of `/v1/network` at the same tip.
    pub total: u32,
    /// By role (overlapping).
    pub roles: Roles,
    /// Addresses first seen in the blocks of the 24 hours before the last scanned block (walking back until a block older than that).
    pub last_day: Span,
    /// Addresses first seen in the last 720 blocks.
    pub last_window: Span,
    /// Blocks in each bucket but the last, which may hold fewer.
    pub blocks_per_point: u64,
    /// Cumulative series, oldest first.
    pub points: Vec<HistoryPoint>,
    /// The latest addresses seen for the first time, newest first.
    pub latest: Vec<FirstSeen>,
}

fn span(rows: &[Cum], blocks: usize) -> Span {
    let n = rows.len();
    let blocks = blocks.min(n);
    let before = n - blocks;
    let end = rows[n - 1];
    let start_total = before.checked_sub(1).map_or(0, |i| rows[i].total);
    let start_ts = before.checked_sub(1).map_or(rows[0].timestamp, |i| rows[i].timestamp);
    Span {
        blocks: u64::try_from(blocks).unwrap_or(0),
        seconds: end.timestamp.saturating_sub(start_ts),
        new: end.total - start_total,
    }
}

fn view(scan: &Scan, tip: u64, points: usize) -> Option<NetworkHistory> {
    let rows = &scan.rows;
    let count = rows.len();
    let end = *rows.last()?;
    let per = count.div_ceil(points).max(1);
    let mut series = Vec::with_capacity(points + 1);
    let mut start = 0;
    while start < count {
        let last = (start + per).min(count) - 1;
        let (to, from) = (rows[last], start.checked_sub(1).map_or_else(Cum::default, |i| rows[i]));
        let born = std::array::from_fn(|i| to.born[i] - from.born[i]);
        series.push(HistoryPoint {
            height: u64::try_from(last).unwrap_or(0),
            timestamp: to.timestamp,
            total: to.total,
            roles: Roles::of(to.roles),
            new: to.total - from.total,
            born: Roles::of(born),
        });
        start = last + 1;
    }
    // The blocks of the last day: walk back from the tip block until one is older than a day before it.
    let day = rows.iter().rev().take_while(|c| c.timestamp.saturating_add(DAY_SECONDS) >= end.timestamp).count();
    Some(NetworkHistory {
        height: u64::try_from(count - 1).unwrap_or(0),
        tip,
        complete: u64::try_from(count - 1).is_ok_and(|h| h >= tip),
        timestamp: end.timestamp,
        total: end.total,
        roles: Roles::of(end.roles),
        last_day: span(rows, day),
        last_window: span(rows, usize::try_from(WINDOW_BLOCKS).unwrap_or(720)),
        blocks_per_point: u64::try_from(per).unwrap_or(1),
        points: series,
        latest: scan
            .recent
            .iter()
            .rev()
            .map(|s| FirstSeen {
                address: s.address.clone(),
                height: s.height,
                timestamp: s.timestamp,
                role: ROLE_NAMES[s.role],
            })
            .collect(),
    })
}

/// The scan of one store.
#[derive(Default)]
struct Entry {
    scan: Mutex<Scan>,
}

/// One scan per store the process serves (normally one). The store's address is the key: a replaced chain is caught by the hash check.
fn entry(key: usize) -> Arc<Entry> {
    static ENTRIES: OnceLock<Mutex<HashMap<usize, Arc<Entry>>>> = OnceLock::new();
    let mut m = ENTRIES.get_or_init(Mutex::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(m.entry(key).or_default())
}

/// What a read found.
#[derive(Debug)]
enum Read {
    /// The store holds no block.
    Empty,
    /// The scan has not read its first block yet (the store is slow): ask again.
    Building,
    Ready(NetworkHistory),
}

/// Reads (and extends) the history of `store` for a series of about `points` points.
fn read(entry: &Entry, store: &dyn Store, points: usize, budget: Duration) -> Result<Read, IndexError> {
    let Some((tip, _)) = store.tip()? else { return Ok(Read::Empty) };
    let mut scan = entry.scan.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scan.advance(store, tip, budget)?;
    Ok(view(&scan, tip, points).map_or(Read::Building, Read::Ready))
}

#[derive(Deserialize)]
pub(crate) struct HistoryQuery {
    points: Option<u32>,
}

/// `GET /v1/network/history`: the exact growth of the addresses the chain has shown.
pub(crate) async fn network_history(
    State(api): State<Arc<Api>>,
    Query(q): Query<HistoryQuery>,
) -> Reply<NetworkHistory> {
    let points = q
        .points
        .map_or(DEFAULT_POINTS, |p| usize::try_from(p).unwrap_or(DEFAULT_POINTS))
        .clamp(*POINTS.start(), *POINTS.end());
    let key = Arc::as_ptr(&api.store).cast::<()>() as usize;
    let entry = entry(key);
    match api.blocking(move |s| read(&entry, s, points, BUDGET)).await? {
        Read::Ready(h) => Ok(axum::Json(h)),
        Read::Empty => Err(ApiError::not_found()),
        Read::Building => {
            Err(ApiError::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "the address history is being read"))
        }
    }
}

/// An address of the list, before its balance is known.
#[derive(Debug, Clone)]
pub(crate) struct Named {
    pub(crate) address: Arc<str>,
    pub(crate) first_height: u64,
    pub(crate) roles: Vec<&'static str>,
}

/// A slice of the addresses, in the order they appeared.
#[derive(Debug)]
pub(crate) struct Names {
    pub(crate) height: u64,
    pub(crate) complete: bool,
    pub(crate) total: u32,
    pub(crate) list: Vec<Named>,
}

fn slice(scan: &Scan, tip: u64, from: usize, limit: usize) -> Option<Names> {
    let height = u64::try_from(scan.rows.len().checked_sub(1)?).unwrap_or(0);
    let list = scan
        .order
        .iter()
        .skip(from)
        .take(limit)
        .map(|(address, first_height)| {
            let mask = scan.seen.get(address).copied().unwrap_or(0);
            let roles = (0..ROLE_NAMES.len()).filter(|r| mask & (1 << r) != 0).map(|r| ROLE_NAMES[r]).collect();
            Named { address: Arc::clone(address), first_height: *first_height, roles }
        })
        .collect();
    Some(Names { height, complete: height >= tip, total: u32::try_from(scan.order.len()).unwrap_or(u32::MAX), list })
}

/// The addresses from position `from`, after extending the scan as the history route does.
pub(crate) async fn names(api: &Api, from: usize, limit: usize) -> Result<Names, ApiError> {
    let entry = entry(Arc::as_ptr(&api.store).cast::<()>() as usize);
    let found = api
        .blocking(move |store| {
            let Some((tip, _)) = store.tip()? else { return Ok(None) };
            let mut scan = entry.scan.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            scan.advance(store, tip, BUDGET)?;
            Ok(Some(slice(&scan, tip, from, limit)))
        })
        .await?;
    match found {
        Some(Some(names)) => Ok(names),
        Some(None) => {
            Err(ApiError::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "the address history is being read"))
        }
        None => Err(ApiError::not_found()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_indexer::{BlockRow, MemoryStore, ShareRow, TxRow};

    fn tx(height: u64, position: u32, sender: &str, recipient: Option<&str>) -> TxRow {
        TxRow {
            id: format!("t{height}-{position}"),
            height,
            position,
            sender: sender.into(),
            nonce: 0,
            fee: 1,
            kind: "transfer".into(),
            recipient: recipient.map(Into::into),
            amount: recipient.map(|_| 1),
            table_id: None,
            memo: None,
            duration_blocks: None,
        }
    }

    fn block(height: u64, prev: &str, miner: &str, shares: &[&str], txs: Vec<TxRow>) -> Indexed {
        Indexed {
            block: BlockRow {
                height,
                hash: format!("{height:064x}"),
                prev_hash: prev.into(),
                timestamp: 1_000 + height * 100,
                table_id: 1003,
                table_version: 1,
                difficulty_bits: 0,
                rarity_bits: 0,
                miner: miner.into(),
                trace_digest: String::new(),
                nonce: String::new(),
                tx_count: u32::try_from(txs.len()).unwrap_or(0),
                share_count: u32::try_from(shares.len()).unwrap_or(0),
            },
            txs,
            shares: shares
                .iter()
                .enumerate()
                .map(|(i, m)| ShareRow {
                    height,
                    position: u32::try_from(i).unwrap_or(0),
                    miner: (*m).into(),
                    commitment: String::new(),
                })
                .collect(),
        }
    }

    /// A chain where addresses overlap between roles and blocks.
    fn chain() -> MemoryStore {
        let s = MemoryStore::default();
        let mut prev = String::new();
        let blocks = [
            block(0, "", "GENESIS", &[], vec![]),
            block(1, "", "a", &[], vec![]),
            block(2, "", "b", &["a", "c"], vec![tx(2, 0, "a", Some("d"))]),
            block(3, "", "a", &["c"], vec![tx(3, 0, "d", Some("a")), tx(3, 1, "e", None)]),
            block(4, "", "f", &["g"], vec![]),
        ];
        for mut b in blocks {
            b.block.prev_hash.clone_from(&prev);
            prev.clone_from(&b.block.hash);
            s.append(&b).unwrap();
        }
        s
    }

    fn run(s: &MemoryStore, points: usize) -> NetworkHistory {
        ready(read(&Entry::default(), s, points, Duration::from_secs(5)).unwrap())
    }

    fn ready(r: Read) -> NetworkHistory {
        match r {
            Read::Ready(h) => h,
            other => panic!("expected a history, got {other:?}"),
        }
    }

    #[test]
    fn the_total_is_the_stores_own_address_count() {
        let s = chain();
        let h = run(&s, 120);
        // GENESIS is not counted; a, b, c, d, e, f, g are.
        assert_eq!(u64::from(h.total), s.address_count().unwrap());
        assert_eq!(h.total, 7);
        assert!(h.complete);
        assert_eq!((h.height, h.tip), (4, 4));
    }

    #[test]
    fn roles_overlap_and_born_splits_the_new_addresses_exactly() {
        let h = run(&chain(), 120);
        // miners a, b, f; share holders a, c, g; senders a, d, e; recipients d, a.
        assert_eq!(h.roles, Roles { miners: 3, share_holders: 3, senders: 3, recipients: 2 });
        let born: u32 =
            h.points.iter().map(|p| p.born.miners + p.born.share_holders + p.born.senders + p.born.recipients).sum();
        assert_eq!(born, h.total, "every address is born once");
        // One point per block: block 2 revealed b (miner), c (share holder) and d (recipient); a was already known.
        let two = &h.points[2];
        assert_eq!(
            (two.new, two.born.miners, two.born.share_holders, two.born.senders, two.born.recipients),
            (3, 1, 1, 0, 1)
        );
        let totals: Vec<u32> = h.points.iter().map(|p| p.total).collect();
        assert_eq!(totals, vec![0, 1, 4, 5, 7]);
    }

    #[test]
    fn buckets_add_up_and_the_last_ones_are_short() {
        let h = run(&chain(), 8);
        assert_eq!(h.blocks_per_point, 1, "five blocks fit in eight points");
        let s = MemoryStore::default();
        let mut prev = String::new();
        for i in 0..20 {
            let mut b = block(i, "", &format!("m{i}"), &[], vec![]);
            b.block.prev_hash.clone_from(&prev);
            prev.clone_from(&b.block.hash);
            s.append(&b).unwrap();
        }
        let h = run(&s, 8);
        assert_eq!(h.blocks_per_point, 3);
        assert_eq!(h.points.len(), 7);
        assert_eq!(h.points.last().map(|p| p.height), Some(19));
        assert_eq!(h.points.iter().map(|p| p.new).sum::<u32>(), h.total);
        assert_eq!(h.total, 19, "the genesis winner is not an address that acted");
    }

    #[test]
    fn last_window_and_last_day_count_new_addresses_only() {
        let h = run(&chain(), 120);
        // All five blocks are within a day of the tip and within 720 blocks: the span covers the whole chain.
        assert_eq!((h.last_day.blocks, h.last_day.new), (5, 7));
        assert_eq!((h.last_window.blocks, h.last_window.new), (5, 7));
        assert_eq!(h.latest.first().map(|s| (s.address.as_str(), s.height, s.role)), Some(("g", 4, "share_holder")));
        assert!(h.latest.len() <= LATEST);
    }

    #[test]
    fn a_replaced_chain_restarts_the_scan() {
        let s = chain();
        let e = Entry::default();
        let first = ready(read(&e, &s, 120, Duration::from_secs(5)).unwrap());
        assert_eq!(first.total, 7);
        // Roll back to height 2 and mine a different block 3 with new addresses.
        s.rollback_to(2).unwrap();
        let prev = s.hash_at(2).unwrap().unwrap();
        let mut b = block(3, &prev, "x", &["y"], vec![]);
        b.block.hash = format!("{:064x}", 0xfff3_u64);
        s.append(&b).unwrap();
        let again = ready(read(&e, &s, 120, Duration::from_secs(5)).unwrap());
        assert_eq!(u64::from(again.total), s.address_count().unwrap());
        assert_eq!(again.height, 3);
        assert!(again.latest.iter().any(|f| f.address == "x"));
        assert!(!again.latest.iter().any(|f| f.address == "f"), "the replaced block's winner is gone");
    }

    #[test]
    fn the_list_names_every_counted_address_once_and_pages_without_a_gap() {
        let store = chain();
        let (tip, _) = store.tip().unwrap().unwrap();
        let mut scan = Scan::default();
        scan.advance(&store, tip, Duration::from_secs(5)).unwrap();
        let all = slice(&scan, tip, 0, 1_000).unwrap();
        assert!(all.complete);
        assert_eq!(u64::from(all.total), store.address_count().unwrap());
        assert_eq!(all.list.len(), usize::try_from(all.total).unwrap());
        let distinct: std::collections::HashSet<_> = all.list.iter().map(|n| Arc::clone(&n.address)).collect();
        assert_eq!(distinct.len(), all.list.len());
        assert!(all.list.windows(2).all(|w| w[0].first_height <= w[1].first_height));
        assert!(all.list.iter().all(|n| !n.roles.is_empty()));
        let paged: Vec<_> = (0..all.list.len())
            .step_by(2)
            .flat_map(|from| slice(&scan, tip, from, 2).unwrap().list)
            .map(|n| n.address)
            .collect();
        assert_eq!(paged, all.list.iter().map(|n| Arc::clone(&n.address)).collect::<Vec<_>>());
        assert!(slice(&scan, tip, usize::MAX, 10).unwrap().list.is_empty());
    }

    #[test]
    fn an_empty_store_has_no_history() {
        assert!(matches!(read(&Entry::default(), &MemoryStore::default(), 120, BUDGET).unwrap(), Read::Empty));
    }

    #[test]
    fn a_budget_of_nothing_stops_early_and_says_so() {
        let s = chain();
        let r = read(&Entry::default(), &s, 120, Duration::ZERO).unwrap();
        assert!(matches!(r, Read::Building), "nothing scanned yet: no figures rather than zeros");
    }
}
