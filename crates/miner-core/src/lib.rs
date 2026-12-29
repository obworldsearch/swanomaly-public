//! # miner-core
//!
//! The attempt loop of Swanomaly Miner (§12.1, §12.3): fresh nonces from the operating system's CSPRNG, attempt seeds, the table
//! engine, the ticket and both hash targets. A winning attempt is public from the start (ADR 0139): its nonce goes in the clear into
//! the block header, or into a share that every node replays. Nothing is sealed and no committee is involved.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rand_core::TryRng;
use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block, ticket_wins_share};
use swanomaly_primitives::block::{Block, BlockBody, ShareLeaf, Template};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_tsf::{CalibrationCurve, Engine, EngineResult, ReferenceEngine, Simulator};

/// Miner failures.
#[derive(Debug, thiserror::Error)]
pub enum MinerError {
    /// No engine for the drawn table in this build.
    #[error("no engine for table {0} version {1}")]
    NoEngine(u32, u32),
    /// The engine failed.
    #[error("engine: {0}")]
    Engine(#[from] swanomaly_tsf::SimError),
    /// Encoding failed.
    #[error("encoding")]
    Encoding,
    /// The operating system's random number generator failed.
    #[error("the operating system's random number generator failed")]
    Entropy,
}

/// One unit of work: a template and the body parts it commits to (§12.2).
#[derive(Clone)]
pub struct Work {
    /// Template T.
    pub template: Template,
    /// H("swanomaly/v1/template", borsh(T)).
    pub template_hash: Hash,
    /// Transactions committed by `tx_root`.
    pub transactions: Vec<SignedTransaction>,
    /// Paid shares of the previous round, as the node gathered and replayed them.
    pub share_payouts: Vec<ShareLeaf>,
}

/// A winning attempt: its trace digest and its nonce, both public.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Winning {
    /// D.
    pub trace_digest: Hash,
    /// The nonce the seed was derived from.
    pub nonce: [u8; 32],
}

/// Largest `pool_share_bits` a pool may use: 2^16 = 65,536 times more frequent than a network share is already far beyond any useful rate.
pub const MAX_POOL_SHARE_BITS: u32 = 16;

/// The ticket half of the pool-share condition (docs/POOL-OPERATORS.md): `ticket < T_hash(L - b - 2 bits - extra_bits)`, or a network
/// share ([`ticket_wins_share`]). The rarity half is the one of a network share, so **every network share is a pool share**, whatever
/// `extra_bits` is. In the open lottery (`rarity_bits` = 0) a network share is 6 bits easier than a block, not 2: `extra_bits` up to 4
/// then gives the network shares alone, and above 4 a pool share is `2^(extra_bits - 4)` times more frequent. The base of 2 bits stays, so
/// that the terms a pool already states keep their meaning. Off-chain only: no consensus rule uses it.
#[must_use]
pub fn ticket_wins_pool_share(ticket: &Hash, l: i64, rarity_bits: i64, extra_bits: u32) -> bool {
    let extra = i64::from(extra_bits.min(MAX_POOL_SHARE_BITS)) * swanomaly_primitives::params::BIT_UNIT;
    let level = l
        .saturating_sub(rarity_bits)
        .saturating_sub(swanomaly_primitives::params::SHARE_HASH_OFFSET)
        .saturating_sub(extra);
    ticket_wins_share(ticket, l, rarity_bits)
        || swanomaly_consensus::difficulty::meets(ticket, &swanomaly_consensus::difficulty::hash_target(level))
}

/// An attempt that met the share condition, with whether it also meets the network share condition (and so is paid by the chain).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareHit {
    /// The attempt.
    pub winning: Winning,
    /// True when the attempt is a network share; false when it only meets the easier pool threshold.
    pub network: bool,
}

/// Counters shown by the miner.
#[derive(Debug, Default)]
pub struct Stats {
    /// Attempts run.
    pub attempts: AtomicU64,
    /// Attempts meeting the share condition.
    pub shares: AtomicU64,
    /// Attempts meeting the block condition.
    pub blocks: AtomicU64,
}

/// The engines built into this miner. ATM-11 runs its reference engine with the devnet
/// calibration; other tables arrive as signed packages (§9.12).
pub fn engine_for(table_id: u32, version: u32) -> Result<Box<dyn Engine + Send>, MinerError> {
    use table_atm_11_v1::{Atm11, CHECKPOINTS, calibration};
    if (table_id, version) == (Atm11::TABLE_ID, Atm11::VERSION) && calibration::CALIBRATED {
        let curve = CalibrationCurve {
            cal_min: calibration::CURVE_MIN,
            cal_max: calibration::CURVE_MAX,
            thresholds: calibration::CURVE.to_vec(),
        };
        return Ok(Box::new(ReferenceEngine::<Atm11, CHECKPOINTS>::new(curve)));
    }
    Err(MinerError::NoEngine(table_id, version))
}

/// The golden vectors file of a table version of the mainnet launch set (ADR 0157, ADR 0166), embedded in the miner so that the start-up
/// check (§12.4) runs for every table the miner can be drawn, not only for the built-in reference table. Each file is the one of the
/// table's folder (`tables/<code>/v<n>/golden/v<n>.json`). A table added later needs its file added here: a miner never mines a table
/// it cannot check.
fn launch_golden(table_id: u32, version: u32) -> Option<&'static str> {
    Some(match (table_id, version) {
        (1003, 2) => include_str!("../../../tables/atm-03/v2/golden/v2.json"),
        (1004, 1) => include_str!("../../../tables/atm-04/v1/golden/v1.json"),
        (9001, 2) => include_str!("../../../tables/swx-01/v2/golden/v2.json"),
        (8006, 1) => include_str!("../../../tables/spa-06/v1/golden/v1.json"),
        (9004, 1) => include_str!("../../../tables/swx-04/v1/golden/v1.json"),
        (15001, 2) => include_str!("../../../tables/fin-01/v2/golden/v2.json"),
        (23012, 2) => include_str!("../../../tables/phy-12/v2/golden/v2.json"),
        _ => return None,
    })
}

/// Golden vectors `(seed, trace digest)` of the built-in table version and of the tables of the mainnet launch set (§9.8).
///
/// # Errors
/// [`MinerError::NoEngine`] for a table whose vectors are not embedded.
pub fn golden_vectors(table_id: u32, version: u32) -> Result<Vec<([u8; 32], Hash)>, MinerError> {
    use table_atm_11_v1::{Atm11, GOLDEN_V1};
    if (table_id, version) == (Atm11::TABLE_ID, Atm11::VERSION) {
        return parse_golden(GOLDEN_V1);
    }
    parse_golden(launch_golden(table_id, version).ok_or(MinerError::NoEngine(table_id, version))?)
}

/// Parses the golden vectors file of any table version (`tables/<code>/v<n>/golden/v<n>.json`): `(seed, trace digest)` pairs.
pub fn parse_golden(json: &str) -> Result<Vec<([u8; 32], Hash)>, MinerError> {
    let doc: serde_json::Value = serde_json::from_str(json).map_err(|_| MinerError::Encoding)?;
    let hex32 = |v: &serde_json::Value| -> Result<[u8; 32], MinerError> {
        let bytes = hex::decode(v.as_str().ok_or(MinerError::Encoding)?).map_err(|_| MinerError::Encoding)?;
        bytes.try_into().map_err(|_| MinerError::Encoding)
    };
    doc["vectors"]
        .as_array()
        .ok_or(MinerError::Encoding)?
        .iter()
        .map(|v| Ok((hex32(&v["seed"])?, hex32(&v["trace_digest"])?)))
        .collect()
}

/// Runs the first `count` golden vectors through an engine and returns how many match (§12.4:
/// an engine mines only after it reproduces the reference simulator bit for bit).
pub fn self_test(engine: &mut dyn Engine, count: usize) -> Result<(usize, usize), MinerError> {
    let (table_id, version) = engine.table();
    let vectors = golden_vectors(table_id, version)?;
    self_test_with(engine, &vectors, count)
}

/// As [`self_test`], with the vectors of the caller (any table: the golden file of its folder).
pub fn self_test_with(
    engine: &mut dyn Engine,
    vectors: &[([u8; 32], Hash)],
    count: usize,
) -> Result<(usize, usize), MinerError> {
    let (table_id, version) = engine.table();
    let vectors = vectors.get(..count.min(vectors.len())).unwrap_or_default();
    let seeds: Vec<[u8; 32]> = vectors.iter().map(|(s, _)| *s).collect();
    let mut out = vec![EngineResult::default(); seeds.len()];
    engine.run_batch(&seeds, engine_rarity_floor(table_id, version), &mut out)?;
    let matching = vectors.iter().zip(&out).filter(|((_, d), r)| r.trace_digest == *d).count();
    Ok((matching, vectors.len()))
}

/// The rarity to give an engine for a template: an engine needs a level of its curve, also in the open lottery (`rarity_bits` = 0),
/// where its answer on the score is not read.
#[must_use]
pub fn engine_rarity(rarity_bits: i64) -> i64 {
    if rarity_bits == 0 { engine_rarity_floor(0, 0) } else { rarity_bits }
}

/// A run the node scores zero, which the open lottery refuses: only ATM-04 rejects a seed at its start.
fn rejected_at_start(table_id: u32, seed: &[u8; 32]) -> bool {
    table_id == 1_004 && table_atm_04_v1::State::new(seed, None).rejected()
}

/// A rarity the built-in calibration covers, for runs where only D matters.
fn engine_rarity_floor(_table_id: u32, _version: u32) -> i64 {
    table_atm_11_v1::calibration::CURVE_MIN.saturating_add(swanomaly_primitives::params::SHARE_RARITY_OFFSET)
}

/// Benchmark mode (§12.4): runs random attempts on `threads` engines for `duration` and returns
/// the number of attempts completed.
pub fn benchmark(
    table_id: u32,
    version: u32,
    threads: usize,
    duration: std::time::Duration,
) -> Result<u64, MinerError> {
    let engines = (0..threads.max(1)).map(|_| engine_for(table_id, version)).collect::<Result<Vec<_>, _>>()?;
    let stop = AtomicBool::new(false);
    let done = AtomicU64::new(0);
    let rarity = engine_rarity_floor(table_id, version);
    let failure = std::thread::scope(|scope| {
        let workers: Vec<_> = engines
            .into_iter()
            .map(|mut engine| {
                let (stop, done) = (&stop, &done);
                scope.spawn(move || -> Result<(), MinerError> {
                    let mut rng = rand::rng();
                    let mut seeds = [[0u8; 32]; 8];
                    let mut out = [EngineResult::default(); 8];
                    while !stop.load(Ordering::Relaxed) {
                        for s in &mut seeds {
                            rand::RngExt::fill(&mut rng, s);
                        }
                        engine.run_batch(&seeds, rarity, &mut out)?;
                        done.fetch_add(8, Ordering::Relaxed);
                    }
                    Ok(())
                })
            })
            .collect();
        std::thread::sleep(duration);
        stop.store(true, Ordering::Relaxed);
        workers.into_iter().find_map(|w| w.join().unwrap_or(Err(MinerError::Encoding)).err())
    });
    failure.map_or_else(|| Ok(done.load(Ordering::Relaxed)), Err)
}

/// Runs batches of attempts on `work` until one wins a block or `stop` is set (§12.3 steps 2–5).
pub fn search(
    work: &Work,
    engine: &mut dyn Engine,
    batch: usize,
    stop: &AtomicBool,
    stats: &Stats,
) -> Result<Option<Winning>, MinerError> {
    search_with_shares(work, engine, batch, stop, stats, None)
}

/// Like [`search`], and hands every attempt that meets the share condition to `on_share`, which
/// seals it at once (§12.3 step 3). An attempt that wins a block is not also a share.
pub fn search_with_shares(
    work: &Work,
    engine: &mut dyn Engine,
    batch: usize,
    stop: &AtomicBool,
    stats: &Stats,
    on_share: Option<&dyn Fn(Winning)>,
) -> Result<Option<Winning>, MinerError> {
    match on_share {
        Some(sink) => search_inner(work, engine, batch, stop, stats, None, &|hit| sink(hit.winning)),
        None => search_inner(work, engine, batch, stop, stats, None, &|_| {}),
    }
}

/// Pool mode: like [`search_with_shares`], but every attempt that meets the pool-share condition (a network share made `pool_bits` bits
/// easier, see [`ticket_wins_pool_share`]) goes to `on_share` with a flag that says whether it is also a network share. A block
/// is still returned, never also reported as a share.
pub fn search_with_pool_shares(
    work: &Work,
    engine: &mut dyn Engine,
    batch: usize,
    stop: &AtomicBool,
    stats: &Stats,
    pool_bits: u32,
    on_share: &dyn Fn(ShareHit),
) -> Result<Option<Winning>, MinerError> {
    search_inner(work, engine, batch, stop, stats, Some(pool_bits), on_share)
}

fn search_inner(
    work: &Work,
    engine: &mut dyn Engine,
    batch: usize,
    stop: &AtomicBool,
    stats: &Stats,
    pool_bits: Option<u32>,
    on_share: &dyn Fn(ShareHit),
) -> Result<Option<Winning>, MinerError> {
    let t = &work.template;
    let mut nonces = vec![[0u8; 32]; batch];
    let mut results = vec![EngineResult::default(); batch];
    while !stop.load(Ordering::Relaxed) {
        // Nonces straight from the operating system's CSPRNG (§12.3 step 2): distinct from other miners' on this template.
        rand::rngs::SysRng.try_fill_bytes(nonces.as_flattened_mut()).map_err(|_| MinerError::Entropy)?;
        let seeds: Vec<[u8; 32]> = nonces.iter().map(|n| attempt_seed(&work.template_hash, n)).collect();
        engine.run_batch(&seeds, engine_rarity(t.rarity_bits), &mut results)?;
        let open = t.rarity_bits == 0;
        stats.attempts.fetch_add(batch as u64, Ordering::Relaxed);
        let mut found = None;
        for (i, r) in results.iter().enumerate() {
            let tk = ticket(&r.trace_digest, &work.template_hash);
            let counts = |meets: bool| if open { !rejected_at_start(t.table_id, &seeds[i]) } else { meets };
            if found.is_none()
                && ticket_wins_block(&tk, t.difficulty_bits, t.rarity_bits)
                && counts(r.meets_block_rarity)
            {
                stats.blocks.fetch_add(1, Ordering::Relaxed);
                found = Some(Winning { trace_digest: r.trace_digest, nonce: nonces[i] });
                continue;
            }
            if !open && !r.meets_share_rarity {
                continue;
            }
            let network = ticket_wins_share(&tk, t.difficulty_bits, t.rarity_bits);
            let wanted = network
                || pool_bits.is_some_and(|bits| ticket_wins_pool_share(&tk, t.difficulty_bits, t.rarity_bits, bits));
            if wanted && counts(r.meets_share_rarity) {
                stats.shares.fetch_add(1, Ordering::Relaxed);
                on_share(ShareHit { winning: Winning { trace_digest: r.trace_digest, nonce: nonces[i] }, network });
            }
        }
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The share a winning attempt makes: the template, the nonce and the trace digest, which every node replays (ADR 0139).
#[must_use]
pub fn share_of(work: &Work, share: &Winning) -> ShareLeaf {
    ShareLeaf {
        template: work.template.clone(),
        nonce: share.nonce,
        trace_digest: share.trace_digest,
        ticket: ticket(&share.trace_digest, &work.template_hash),
    }
}

/// The block of a winning attempt: the nonce goes in the header in the clear.
#[must_use]
pub fn assemble(work: &Work, winning: &Winning) -> Block {
    Block {
        header: work.template.clone().into_header(winning.trace_digest, winning.nonce),
        body: BlockBody { transactions: work.transactions.clone(), share_payouts: work.share_payouts.clone() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_reproduces_golden_vectors_and_benchmarks() {
        let mut engine = engine_for(1011, 1).unwrap();
        assert_eq!(self_test(engine.as_mut(), 32).unwrap(), (32, 32));
        assert_eq!(golden_vectors(1011, 1).unwrap().len(), 1000);
        assert!(matches!(golden_vectors(1012, 1), Err(MinerError::NoEngine(1012, 1))));
        assert!(benchmark(1011, 1, 2, std::time::Duration::from_millis(200)).unwrap() >= 16);
    }

    #[test]
    fn engines_and_stop() {
        assert!(matches!(engine_for(9_999, 1), Err(MinerError::NoEngine(9_999, 1))));
        let stop = AtomicBool::new(true);
        let mut engine = engine_for(1011, 1).unwrap();
        let template = Template {
            version: 1,
            chain_id: 3,
            height: 1,
            prev_hash: [0; 32],
            timestamp: 0,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 12 * 65_536,
            rarity_bits: 9 * 65_536,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: swanomaly_primitives::Address([0; 21]),
        };
        let work =
            Work { template_hash: template.hash().unwrap(), template, transactions: vec![], share_payouts: vec![] };
        let stats = Stats::default();
        assert!(search(&work, engine.as_mut(), 4, &stop, &stats).unwrap().is_none(), "stopped before any batch");
        assert_eq!(stats.attempts.load(Ordering::Relaxed), 0);
    }
}

#[cfg(test)]
mod pool_rule_tests {
    use super::*;
    use swanomaly_primitives::params::BIT_UNIT;

    fn tickets(n: u32) -> impl Iterator<Item = Hash> {
        (0..n).map(|i| ticket(&swanomaly_consensus::lottery::trace_digest(&i.to_le_bytes()), &[7; 32]))
    }

    #[test]
    fn zero_extra_bits_is_the_network_share_rule() {
        let (l, b) = (14 * BIT_UNIT, 6 * BIT_UNIT);
        for t in tickets(5_000) {
            assert_eq!(ticket_wins_pool_share(&t, l, b, 0), ticket_wins_share(&t, l, b));
        }
    }

    #[test]
    fn every_network_share_is_a_pool_share_and_a_pool_share_is_more_frequent() {
        let (l, b) = (20 * BIT_UNIT, 6 * BIT_UNIT); // share hash bits = 12
        let (mut network, mut pool) = (0u32, 0u32);
        for t in tickets(60_000) {
            let n = ticket_wins_share(&t, l, b);
            let p = ticket_wins_pool_share(&t, l, b, 4);
            assert!(!n || p, "a network share must be a pool share");
            network += u32::from(n);
            pool += u32::from(p);
        }
        // Expected 15 network shares and 234 pool shares (16 times more).
        assert!(network > 3 && network < 40, "{network}");
        assert!(pool > 150 && pool < 330, "{pool}");
    }

    #[test]
    fn in_the_open_lottery_every_network_share_is_a_pool_share_for_every_setting() {
        let l = 14 * BIT_UNIT; // a network share is 6 bits easier: 8 hash bits
        let mut network = 0u32;
        let mut pool = [0u32; MAX_POOL_SHARE_BITS as usize + 1];
        for t in tickets(60_000) {
            let n = ticket_wins_share(&t, l, 0);
            network += u32::from(n);
            for bits in 0..=MAX_POOL_SHARE_BITS {
                let p = ticket_wins_pool_share(&t, l, 0, bits);
                assert!(!n || p, "{bits} bits refuse a network share");
                pool[bits as usize] += u32::from(p);
            }
        }
        // Expected 234 network shares. Up to 4 bits a pool share is a network share; 6 bits make it 4 times more frequent.
        assert!(network > 150 && network < 330, "{network}");
        assert!(pool[..=4].iter().all(|n| *n == network), "{pool:?}");
        assert!(pool[6] > 3 * network && pool[6] < 5 * network, "{pool:?}");
    }

    #[test]
    fn more_bits_never_loses_a_share_and_the_bits_are_capped() {
        let (l, b) = (20 * BIT_UNIT, 6 * BIT_UNIT);
        for t in tickets(3_000) {
            let mut previous = false;
            for bits in 0..=MAX_POOL_SHARE_BITS {
                let now = ticket_wins_pool_share(&t, l, b, bits);
                assert!(now || !previous, "an easier threshold lost a share");
                previous = now;
            }
            assert_eq!(
                ticket_wins_pool_share(&t, l, b, MAX_POOL_SHARE_BITS),
                ticket_wins_pool_share(&t, l, b, MAX_POOL_SHARE_BITS + 40)
            );
        }
    }

    #[test]
    fn pool_search_reports_network_and_pool_only_shares() {
        let mut engine = engine_for(1011, 1).unwrap();
        let template = Template {
            version: 1,
            chain_id: 3,
            height: 1,
            prev_hash: [0; 32],
            timestamp: 0,
            table_id: 1011,
            table_version: 1,
            // Rarity of a share is 4 bits; the ticket half is a 2-bit share target, so a block is rare and pool shares are common.
            difficulty_bits: 14 * BIT_UNIT,
            rarity_bits: 8 * BIT_UNIT,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: swanomaly_primitives::Address([5; 21]),
        };
        let work =
            Work { template_hash: template.hash().unwrap(), template, transactions: vec![], share_payouts: vec![] };
        let stop = AtomicBool::new(false);
        let stats = Stats::default();
        let hits = std::sync::Mutex::new(Vec::new());
        let collect = |h: ShareHit| {
            hits.lock().unwrap().push(h);
            if hits.lock().unwrap().len() >= 6 {
                stop.store(true, Ordering::Relaxed);
            }
        };
        let _ = search_with_pool_shares(&work, engine.as_mut(), 8, &stop, &stats, 6, &collect).unwrap();
        let hits = hits.into_inner().unwrap();
        assert!(hits.len() >= 6);
        for h in &hits {
            let tk = ticket(&h.winning.trace_digest, &work.template_hash);
            assert!(ticket_wins_pool_share(&tk, 14 * BIT_UNIT, 8 * BIT_UNIT, 6));
            assert_eq!(h.network, ticket_wins_share(&tk, 14 * BIT_UNIT, 8 * BIT_UNIT));
        }
    }
}

#[cfg(test)]
mod launch_golden_tests {
    use super::*;

    /// Review 2026-12-19, L-5: the golden vectors of every mainnet launch table are inside the miner.
    #[test]
    fn every_launch_table_has_its_golden_vectors() {
        for (id, v) in [(1003, 2), (1004, 1), (9001, 2), (8006, 1), (9004, 1), (15001, 2), (23012, 2), (1011, 1)] {
            let vectors = golden_vectors(id, v).unwrap_or_else(|e| panic!("table {id} v{v}: {e}"));
            assert_eq!(vectors.len(), 1000, "table {id} v{v}");
            if let Some(text) = launch_golden(id, v) {
                let doc: serde_json::Value = serde_json::from_str(text).unwrap();
                assert_eq!(doc["table_id"], id, "the embedded file of table {id} v{v} is another table's");
            }
        }
        assert!(golden_vectors(9_999, 1).is_err());
    }
}
