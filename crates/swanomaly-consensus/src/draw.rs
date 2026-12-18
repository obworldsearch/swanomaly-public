//! Per-block table draw (§6.5).
//!
//! The table for height h is fixed as soon as block h−1 is known:
//! 1. registry snapshot of Active tables with effective weight `w_t` = base + sponsored, W = Σ `w_t`;
//! 2. `beacon_h` = H("swanomaly/v1/beacon", hash(h−1) ‖ … ‖ hash(h−6)), genesis hash for missing ancestors;
//! 3. r uniform in [0, W) by rejection sampling over the BLAKE3 extendable output, then a walk
//!    over tables sorted by `table_id`.
//!
//! Byte-level choices (XOF source, word order) are recorded in ADR 0006.

use alloc::vec::Vec;

use swanomaly_primitives::hash::tagged_xof;
use swanomaly_primitives::params::BEACON_DEPTH;
use swanomaly_primitives::{Hash, tags};

use crate::error::ConsensusError;

/// One drawable table: id and effective weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// `table_id`.
    pub table_id: u32,
    /// Effective weight base + sponsored.
    pub weight: u64,
}

/// The six ancestor hashes, newest first, padded with the genesis hash (§6.5 step 2).
#[must_use]
pub fn beacon_input(ancestors_newest_first: &[Hash], genesis_hash: &Hash) -> [Hash; BEACON_DEPTH] {
    let mut out = [*genesis_hash; BEACON_DEPTH];
    for (slot, h) in out.iter_mut().zip(ancestors_newest_first.iter()) {
        *slot = *h;
    }
    out
}

fn beacon_reader(ancestors: &[Hash; BEACON_DEPTH]) -> blake3::OutputReader {
    let parts: Vec<&[u8]> = ancestors.iter().map(<[u8; 32]>::as_slice).collect();
    tagged_xof(tags::BEACON, &parts)
}

/// `beacon_h` (§6.5 step 2).
#[must_use]
pub fn beacon(ancestors: &[Hash; BEACON_DEPTH]) -> Hash {
    let mut out = [0u8; 32];
    beacon_reader(ancestors).fill(&mut out);
    out
}

/// Uniform r in [0, W): read little-endian u64 words from the XOF and reject values at or above
/// the largest multiple of W below 2^64.
fn uniform_below(reader: &mut blake3::OutputReader, w: u64) -> u64 {
    let limit = (1u128 << 64) / u128::from(w) * u128::from(w);
    loop {
        let mut word = [0u8; 8];
        reader.fill(&mut word);
        let v = u64::from_le_bytes(word);
        if u128::from(v) < limit {
            return v % w;
        }
    }
}

fn walk(candidates: &[Candidate], reader: &mut blake3::OutputReader) -> Result<u32, ConsensusError> {
    let mut sorted: Vec<Candidate> = candidates.iter().copied().filter(|c| c.weight > 0).collect();
    sorted.sort_by_key(|c| c.table_id);
    if sorted.windows(2).any(|w| w.first().map(|a| a.table_id) == w.get(1).map(|b| b.table_id)) {
        return Err(ConsensusError::DuplicateTable);
    }
    let total =
        sorted.iter().try_fold(0u64, |acc, c| acc.checked_add(c.weight)).ok_or(ConsensusError::WeightOverflow)?;
    if total == 0 {
        return Err(ConsensusError::NoDrawableTable);
    }
    let r = uniform_below(reader, total);
    let mut cumulative = 0u64;
    for c in &sorted {
        cumulative += c.weight;
        if cumulative > r {
            return Ok(c.table_id);
        }
    }
    Err(ConsensusError::NoDrawableTable)
}

/// The table drawn for the next height (§6.5 step 3).
pub fn draw(ancestors: &[Hash; BEACON_DEPTH], active: &[Candidate]) -> Result<u32, ConsensusError> {
    walk(active, &mut beacon_reader(ancestors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    fn ancestors(seed: u8) -> [Hash; BEACON_DEPTH] {
        let mut a = [[0u8; 32]; BEACON_DEPTH];
        for (i, h) in a.iter_mut().enumerate() {
            *h = [seed.wrapping_add(i as u8); 32];
        }
        a
    }

    #[test]
    fn missing_ancestors_use_genesis() {
        let g = [0xEE; 32];
        let input = beacon_input(&[[1; 32]], &g);
        assert_eq!(input[0], [1; 32]);
        assert!(input[1..].iter().all(|h| *h == g));
    }

    #[test]
    fn draw_is_deterministic_and_order_independent() {
        let tables = [
            Candidate { table_id: 1011, weight: 100 },
            Candidate { table_id: 1001, weight: 60 },
            Candidate { table_id: 29005, weight: 25 },
        ];
        let mut reversed = tables;
        reversed.reverse();
        for s in 0..50u8 {
            assert_eq!(draw(&ancestors(s), &tables).unwrap(), draw(&ancestors(s), &reversed).unwrap());
        }
    }

    #[test]
    fn draw_frequencies_follow_weights() {
        let tables = [
            Candidate { table_id: 1, weight: 100 },
            Candidate { table_id: 2, weight: 60 },
            Candidate { table_id: 3, weight: 25 },
        ];
        let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
        let n = 18_500u32;
        for i in 0..n {
            let mut a = [[0u8; 32]; BEACON_DEPTH];
            a[0][..4].copy_from_slice(&i.to_le_bytes());
            *counts.entry(draw(&a, &tables).unwrap()).or_default() += 1;
        }
        // Expected 10,000 / 6,000 / 2,500 out of 18,500; allow 4 standard deviations.
        let close = |got: u32, want: u32| got.abs_diff(want) < 400;
        assert!(close(counts[&1], 10_000), "{counts:?}");
        assert!(close(counts[&2], 6_000), "{counts:?}");
        assert!(close(counts[&3], 2_500), "{counts:?}");
    }

    #[test]
    fn zero_weight_and_empty_registry() {
        assert_eq!(draw(&ancestors(0), &[]), Err(ConsensusError::NoDrawableTable));
        let only_zero = [Candidate { table_id: 5, weight: 0 }, Candidate { table_id: 6, weight: 1 }];
        for s in 0..20 {
            assert_eq!(draw(&ancestors(s), &only_zero).unwrap(), 6);
        }
    }

    #[test]
    fn duplicates_are_rejected() {
        let dup = [Candidate { table_id: 5, weight: 1 }, Candidate { table_id: 5, weight: 2 }];
        assert_eq!(draw(&ancestors(0), &dup), Err(ConsensusError::DuplicateTable));
    }

    #[test]
    fn rejection_never_biases_power_of_two_weights() {
        let mut reader = tagged_xof("swanomaly/v1/beacon", &[b"x"]);
        for _ in 0..1_000 {
            assert!(uniform_below(&mut reader, 1 << 20) < 1 << 20);
            assert!(uniform_below(&mut reader, 3) < 3);
        }
    }
}
