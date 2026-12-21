//! Sponsorship pricing, caps and split (§6.15, Appendix A.6).

use swanomaly_primitives::params::{
    BPS_DENOMINATOR, SPONSOR_BURN_BPS, SPONSOR_CAP_TABLE_BPS, SPONSOR_CAP_TOTAL_BPS, SPONSOR_DURATION_MAX,
    SPONSOR_DURATION_MIN, SPONSOR_P0, SPONSOR_PRICE_SLOPE,
};

use crate::error::ConsensusError;

/// Registry weights at inclusion, used by the price and the caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightSnapshot {
    /// Base weight of the sponsored table.
    pub table_base: u64,
    /// Current sponsored weight of the sponsored table.
    pub table_sponsored: u64,
    /// Sum of every table's sponsored weight.
    pub all_sponsored: u64,
    /// Total effective draw weight W (base + sponsored over all Active tables).
    pub total: u64,
}

/// `PRICE_PER_WEIGHT_BLOCK` = P0 × (1 + 10 × s), s = table sponsored weight / total weight at
/// inclusion, in integer floor arithmetic: P0 + floor(P0 × 10 × sponsored / total).
pub fn price_per_weight_block(snapshot: &WeightSnapshot) -> Result<u64, ConsensusError> {
    if snapshot.total == 0 {
        return Err(ConsensusError::NoDrawableTable);
    }
    let extra = u128::from(SPONSOR_P0) * u128::from(SPONSOR_PRICE_SLOPE) * u128::from(snapshot.table_sponsored)
        / u128::from(snapshot.total);
    u64::try_from(u128::from(SPONSOR_P0) + extra).map_err(|_| ConsensusError::WeightOverflow)
}

/// Outcome of a valid `SponsorTable` transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sponsored {
    /// Added draw weight for the campaign.
    pub added_weight: u64,
    /// Burned at once (50%).
    pub burned: u64,
    /// Sent to `SPONSORSHIP_POOL` for release to round pools (the rest).
    pub to_pool: u64,
}

/// Validates a `SponsorTable` transaction and computes its effect (§6.15):
/// added weight = amount / (duration × price); one table at most 10% of total draw weight and
/// all sponsorships together at most 40%; a transaction that would breach a cap is invalid.
/// The table cap applies to the table's whole effective weight (ADR 0010).
pub fn sponsor(amount: u64, duration_blocks: u32, snapshot: &WeightSnapshot) -> Result<Sponsored, ConsensusError> {
    if !(SPONSOR_DURATION_MIN..=SPONSOR_DURATION_MAX).contains(&duration_blocks) {
        return Err(ConsensusError::InvalidSponsorship);
    }
    let price = price_per_weight_block(snapshot)?;
    let added = u128::from(amount) / (u128::from(duration_blocks) * u128::from(price));
    let added_weight = u64::try_from(added).map_err(|_| ConsensusError::WeightOverflow)?;
    if added_weight == 0 {
        return Err(ConsensusError::InvalidSponsorship);
    }
    let total_after = u128::from(snapshot.total) + u128::from(added_weight);
    // ADR 0171: the cap bounds what sponsors add to the table, not the weight it already has by its base (with seven equal tables each holds 14.3%).
    let table_after = u128::from(snapshot.table_sponsored) + u128::from(added_weight);
    let all_after = u128::from(snapshot.all_sponsored) + u128::from(added_weight);
    let denom = u128::from(BPS_DENOMINATOR);
    if table_after * denom > total_after * u128::from(SPONSOR_CAP_TABLE_BPS) {
        return Err(ConsensusError::SponsorCapTable);
    }
    if all_after * denom > total_after * u128::from(SPONSOR_CAP_TOTAL_BPS) {
        return Err(ConsensusError::SponsorCapTotal);
    }
    let burned = u64::try_from(u128::from(amount) * u128::from(SPONSOR_BURN_BPS) / denom).unwrap_or(0);
    Ok(Sponsored { added_weight, burned, to_pool: amount - burned })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(table_sponsored: u64, all_sponsored: u64) -> WeightSnapshot {
        WeightSnapshot { table_base: 100, table_sponsored, all_sponsored, total: 18_000 + all_sponsored }
    }

    #[test]
    fn price_rises_with_sponsored_share() {
        assert_eq!(price_per_weight_block(&snap(0, 0)).unwrap(), 40_000);
        // s = 1,000 / 19,000 → 40,000 + floor(400,000 × 1,000 / 19,000) = 61,052
        assert_eq!(price_per_weight_block(&snap(1_000, 1_000)).unwrap(), 61_052);
    }

    #[test]
    fn weight_burn_and_pool() {
        // 100 weight for 720 blocks at 40,000 cygnets = 2.88 SWNM.
        let s = sponsor(2_880_000_000, 720, &snap(0, 0)).unwrap();
        assert_eq!(s.added_weight, 100);
        assert_eq!(s.burned, 1_440_000_000);
        assert_eq!(s.to_pool, 1_440_000_000);
    }

    #[test]
    fn duration_bounds() {
        assert_eq!(sponsor(1 << 40, 719, &snap(0, 0)), Err(ConsensusError::InvalidSponsorship));
        assert_eq!(sponsor(1 << 40, 262_801, &snap(0, 0)), Err(ConsensusError::InvalidSponsorship));
        assert_eq!(sponsor(1, 720, &snap(0, 0)), Err(ConsensusError::InvalidSponsorship), "zero weight");
    }

    #[test]
    fn caps_are_enforced() {
        // Table cap (ADR 0171): w / (18,000 + w) ≤ 5% → w ≤ 947.
        let ok = 947u64 * 720 * 40_000;
        assert!(sponsor(ok, 720, &snap(0, 0)).is_ok());
        let too_much = 948u64 * 720 * 40_000;
        assert_eq!(sponsor(too_much, 720, &snap(0, 0)), Err(ConsensusError::SponsorCapTable));
        // Total cap: 11,000 already sponsored elsewhere out of 29,000. Adding 1,100 keeps this
        // table at 3.7% but takes all sponsorships to 12,100 / 30,100 = 40.2%.
        let s = WeightSnapshot { table_base: 100, table_sponsored: 0, all_sponsored: 11_000, total: 29_000 };
        assert_eq!(sponsor(1_100 * 720 * 40_000, 720, &s), Err(ConsensusError::SponsorCapTotal));
        assert!(sponsor(800 * 720 * 40_000, 720, &s).is_ok());
    }

    /// ADR 0171: with the seven equal launch tables a sponsorship is possible, and the cap is on what the sponsors add.
    #[test]
    fn seven_equal_tables_can_be_sponsored() {
        let seven = WeightSnapshot { table_base: 100, table_sponsored: 0, all_sponsored: 0, total: 700 };
        // w / (700 + w) <= 5% -> w <= 36.
        assert_eq!(sponsor(36 * 720 * 40_000, 720, &seven).unwrap().added_weight, 36);
        assert_eq!(sponsor(37 * 720 * 40_000, 720, &seven), Err(ConsensusError::SponsorCapTable));
        // The table with 36 added is at 136 / 736 = 18.5% of the draw, the most one table can reach.
        let after = WeightSnapshot { table_base: 100, table_sponsored: 36, all_sponsored: 36, total: 736 };
        assert_eq!(sponsor(1_000_000_000, 720, &after), Err(ConsensusError::SponsorCapTable));
    }
}
