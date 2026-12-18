//! Timestamp rules, share selection, fees and fork choice (§6.7, §6.9, §6.14).

use alloc::vec::Vec;

use ruint::aliases::U256;
use swanomaly_primitives::block::ShareLeaf;
use swanomaly_primitives::params::{BASE_FEE_PER_BYTE, MAX_FUTURE_DRIFT, MAX_PAID_SHARES, MTP_WINDOW};

use crate::difficulty::work;
use crate::error::ConsensusError;

/// Median of the previous (up to) 11 timestamps: the element at index len/2 after sorting,
/// as Bitcoin does for short chains (ADR 0006).
#[must_use]
pub fn median_time_past(previous_newest_first: &[u64]) -> Option<u64> {
    let mut window: Vec<u64> = previous_newest_first.iter().take(MTP_WINDOW).copied().collect();
    if window.is_empty() {
        return None;
    }
    window.sort_unstable();
    window.get(window.len() / 2).copied()
}

/// A header timestamp must exceed the median of the previous 11 timestamps and be at most
/// 300 s ahead of the node's clock (§6.9, ADR 0151). The node clock is the only wall-clock input of
/// consensus and is used only here.
pub fn check_timestamp(timestamp: u64, previous_newest_first: &[u64], node_clock: u64) -> Result<(), ConsensusError> {
    if let Some(mtp) = median_time_past(previous_newest_first)
        && timestamp <= mtp
    {
        return Err(ConsensusError::TimestampTooOld);
    }
    if timestamp > node_clock.saturating_add(MAX_FUTURE_DRIFT) {
        return Err(ConsensusError::TimestampTooFarAhead);
    }
    Ok(())
}

/// Keeps at most `MAX_PAID_SHARES` shares: the lowest tickets, ordered by ticket then miner
/// address (§6.7).
#[must_use]
pub fn select_paid_shares(mut certified: Vec<ShareLeaf>) -> Vec<ShareLeaf> {
    certified.sort_by_key(ShareLeaf::sort_key);
    certified.dedup();
    certified.truncate(MAX_PAID_SHARES);
    certified
}

/// Checks that a body's share list is sorted, unique and within the cap (B.3).
pub fn check_share_list(shares: &[ShareLeaf]) -> Result<(), ConsensusError> {
    if shares.len() > MAX_PAID_SHARES {
        return Err(ConsensusError::TooManyShares);
    }
    if shares.windows(2).any(|w| match (w.first(), w.get(1)) {
        (Some(a), Some(b)) => a.sort_key() >= b.sort_key(),
        _ => false,
    }) {
        return Err(ConsensusError::SharesNotSorted);
    }
    Ok(())
}

/// Minimum fee: serialised size × `BASE_FEE_PER_BYTE` (§6.14). Lower fees are invalid.
#[must_use]
pub fn minimum_fee(serialised_len: usize) -> u64 {
    u64::try_from(serialised_len).unwrap_or(u64::MAX).saturating_mul(BASE_FEE_PER_BYTE)
}

/// Cumulative chain work for fork choice (§6.9): Σ floor(2^(L/65,536)), saturating.
#[must_use]
pub fn chain_work(difficulty_bits: &[i64]) -> U256 {
    difficulty_bits.iter().fold(U256::ZERO, |acc, l| acc.saturating_add(work(*l)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_primitives::Address;
    use swanomaly_primitives::block::Template;
    use swanomaly_primitives::params::BIT_UNIT;

    #[test]
    fn mtp_rules() {
        let prev: Vec<u64> = (0..11).map(|i| 2_000 - i * 120).collect();
        assert_eq!(median_time_past(&prev), Some(1_400));
        assert_eq!(check_timestamp(1_400, &prev, 3_000), Err(ConsensusError::TimestampTooOld));
        assert!(check_timestamp(1_401, &prev, 3_000).is_ok());
        assert_eq!(check_timestamp(3_301, &prev, 3_000), Err(ConsensusError::TimestampTooFarAhead));
        assert!(check_timestamp(3_300, &prev, 3_000).is_ok());
        assert_eq!(median_time_past(&[]), None);
        assert_eq!(median_time_past(&[5, 1]), Some(5));
    }

    fn leaf(ticket: u8, miner: u8) -> ShareLeaf {
        let template = Template {
            version: 1,
            chain_id: 3,
            height: 2,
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
            miner: Address::from_ed25519_public_key(&[miner; 32]),
        };
        ShareLeaf { template, nonce: [0; 32], trace_digest: [ticket; 32], ticket: [ticket; 32] }
    }

    #[test]
    fn at_most_the_cap_of_lowest_tickets_are_paid() {
        let shares: Vec<ShareLeaf> = (0..600u32).map(|i| leaf((i % 251) as u8, (i % 7) as u8)).collect();
        let paid = select_paid_shares(shares);
        assert!(paid.len() <= MAX_PAID_SHARES);
        check_share_list(&paid).unwrap();
        assert!(paid.windows(2).all(|w| w[0].ticket <= w[1].ticket));
    }

    #[test]
    fn unsorted_or_duplicate_lists_are_invalid() {
        assert_eq!(check_share_list(&[leaf(2, 0), leaf(1, 0)]), Err(ConsensusError::SharesNotSorted));
        assert_eq!(check_share_list(&[leaf(1, 0), leaf(1, 0)]), Err(ConsensusError::SharesNotSorted));
    }

    #[test]
    fn fees_and_work() {
        assert_eq!(minimum_fee(250), 2_500);
        assert_eq!(chain_work(&[12 * BIT_UNIT, 12 * BIT_UNIT]), U256::from(8_192u32));
    }
}
