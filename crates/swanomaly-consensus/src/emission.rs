//! Emission schedule with its slow-start ramp, block reward allocation, reward maturity, the
//! founder's rolling vesting, testnet-program vesting and the loyalty bonus (§6.11, §6.12, §13.6,
//! ADR 0087, which replaces the slow start and reward lock of ADR 0047).
//!
//! Every function is a pure function of heights, amounts and the genesis parameters
//! ([`TokenomicsParams`]). Nothing here keeps one entry per block.

use swanomaly_primitives::Network;
use swanomaly_primitives::params::{
    BPS_DENOMINATOR, ERA_LENGTH, FEE_BURN_BPS,
    INITIAL_SUBSIDY, LOYALTY_BONUS_BPS, LOYALTY_MIN_PERIODS, LOYALTY_PAYOUT_BLOCKS, LOYALTY_PERIOD_BLOCKS,
    LOYALTY_WINDOW_BLOCKS, MINING_CAP, REWARD_MATURITY_BLOCKS, ROUND_POOL_BPS_OF_M, SHARE_POOL_SLOTS, WINNER_BPS_OF_M,
};
use swanomaly_primitives::state::{FounderVesting, Maturing, TestnetParticipant, TokenomicsParams, Vesting};

/// era(h) = floor(h / 1,000,000).
#[must_use]
pub const fn era(height: u64) -> u64 {
    height / ERA_LENGTH
}

/// The slow-start ramp of a network (genesis parameters, ADR 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ramp {
    /// Ramp length R in blocks (zero: no ramp).
    pub blocks: u64,
    /// Subsidy at the start of the ramp, in basis points of the full subsidy.
    pub initial_bps: u64,
}

impl Ramp {
    /// The ramp of a set of genesis parameters.
    #[must_use]
    pub fn of(params: &TokenomicsParams) -> Ramp {
        Ramp { blocks: params.slow_start_blocks, initial_bps: u64::from(params.slow_start_initial_bps) }
    }

    /// The brief's ramp on a network (75% → 100% over 21,600 blocks, ADR 0115; none on the devnet).
    #[must_use]
    pub fn brief(chain_id: u32) -> Ramp {
        let network = Network::from_chain_id(chain_id).unwrap_or(Network::Mainnet);
        Ramp::of(&TokenomicsParams::brief_defaults(network))
    }
}

/// Era subsidy without the ramp: INITIAL >> era(h), zero once the shift exceeds the width.
fn era_subsidy(height: u64) -> u64 {
    u32::try_from(era(height)).ok().and_then(|e| INITIAL_SUBSIDY.checked_shr(e)).unwrap_or(0)
}

/// The scheduled subsidy at height h (ADR 0087):
///
/// ```text
/// scheduled(0) = 0                                            (genesis, ADR 0005)
/// scheduled(h) = floor(INITIAL × (R × b0 + h × (10,000 − b0)) / (R × 10,000))   for 0 < h < R
/// scheduled(h) = INITIAL >> era(h)                             for h ≥ R
/// ```
///
/// With the brief's values (R = 21,600, b0 = 7,500) this is floor(INITIAL × (64,800 + h) / 86,400):
/// 75% of the subsidy at the start, rising linearly to 100% at block 21,600.
#[must_use]
pub fn scheduled_with(ramp: Ramp, height: u64) -> u64 {
    if height == 0 {
        return 0;
    }
    if height < ramp.blocks {
        let (r, b0) = (u128::from(ramp.blocks), u128::from(ramp.initial_bps.min(BPS_DENOMINATOR)));
        let bps = u128::from(BPS_DENOMINATOR);
        let num = u128::from(INITIAL_SUBSIDY) * (r * b0 + u128::from(height) * (bps - b0));
        // num / den ≤ INITIAL because h < R.
        return u64::try_from(num / (r * bps)).unwrap_or(INITIAL_SUBSIDY);
    }
    era_subsidy(height)
}

/// Σ floor((a × i + b) / m) for i = 0..n, exact, in O(log m) steps (the classic floor-sum
/// reduction). Requires m > 0 and no overflow of a × n + b, which holds for every input below
/// (n < 10^6, a ≤ 10^13, b ≤ 10^19).
fn floor_sum(mut n: u128, mut m: u128, mut a: u128, mut b: u128) -> u128 {
    let mut ans = 0u128;
    loop {
        if a >= m {
            ans += n * n.saturating_sub(1) / 2 * (a / m);
            a %= m;
        }
        if b >= m {
            ans += n * (b / m);
            b %= m;
        }
        let y_max = a * n + b;
        if y_max < m {
            return ans;
        }
        n = y_max / m;
        b = y_max % m;
        core::mem::swap(&mut m, &mut a);
    }
}

/// Σ scheduled(h) for h = 1..=n with n < R, exact and in closed form.
fn ramp_sum(ramp: Ramp, n: u64) -> u128 {
    if n == 0 || ramp.blocks == 0 {
        return 0;
    }
    let (r, b0) = (u128::from(ramp.blocks), u128::from(ramp.initial_bps.min(BPS_DENOMINATOR)));
    let bps = u128::from(BPS_DENOMINATOR);
    let i = u128::from(INITIAL_SUBSIDY);
    // h = j + 1: floor((I (10,000 − b0) j + I (R b0 + 10,000 − b0)) / (R × 10,000)).
    floor_sum(u128::from(n), r * bps, i * (bps - b0), i * (r * b0 + bps - b0))
}

/// Coins the ramp does not emit: Σ (INITIAL − scheduled(h)) for h = 1..R−1 (ADR 0087). They are
/// never created: the mining ceiling is lowered by the same amount, so the cap block and the
/// tail of the schedule are those of the schedule without a ramp. 2,699,875,010,400 cygnets
/// (26,998.750104 SWNM) with the brief's values (ADR 0115).
#[must_use]
pub fn unemitted(ramp: Ramp) -> u64 {
    if ramp.blocks <= 1 {
        return 0;
    }
    let full = u128::from(ramp.blocks - 1) * u128::from(INITIAL_SUBSIDY);
    u64::try_from(full - ramp_sum(ramp, ramp.blocks - 1)).unwrap_or(0)
}

/// Mining ceiling: `MINING_CAP` minus the coins the ramp does not emit (ADR 0087).
#[must_use]
pub fn mining_ceiling(ramp: Ramp) -> u64 {
    MINING_CAP.saturating_sub(unemitted(ramp))
}

/// subsidy(h) = min(scheduled(h), ceiling − mined(h − 1)) (§6.11 as amended by ADR 0087).
#[must_use]
pub fn subsidy_with(ramp: Ramp, height: u64, mined_before: u64) -> u64 {
    scheduled_with(ramp, height).min(mining_ceiling(ramp).saturating_sub(mined_before))
}

/// Total mined by the end of block `height` (closed form over the ramp and the eras, capped at
/// the ceiling).
#[must_use]
pub fn mined_through_with(ramp: Ramp, height: u64) -> u64 {
    let ceiling = mining_ceiling(ramp);
    let mut total: u128 = ramp_sum(ramp, height.min(ramp.blocks.saturating_sub(1)));
    let mut e: u64 = 0;
    while e < 64 {
        let first = (e * ERA_LENGTH).max(ramp.blocks).max(1);
        if first > height {
            break;
        }
        let last = ((e + 1) * ERA_LENGTH - 1).min(height);
        if first <= last {
            total += u128::from(last - first + 1) * u128::from(era_subsidy(first));
        }
        if total >= u128::from(ceiling) {
            return ceiling;
        }
        e += 1;
    }
    u64::try_from(total).unwrap_or(ceiling)
}

/// The subsidy of block `height` as a pure function of the height.
#[must_use]
pub fn subsidy_at(ramp: Ramp, height: u64) -> u64 {
    if height == 0 {
        return 0;
    }
    subsidy_with(ramp, height, mined_through_with(ramp, height - 1))
}

/// Scheduled subsidy with the brief's mainnet ramp.
#[must_use]
pub fn scheduled_subsidy(height: u64) -> u64 {
    scheduled_with(Ramp::brief(Network::Mainnet.chain_id()), height)
}

/// Subsidy with the brief's mainnet ramp.
#[must_use]
pub fn subsidy(height: u64, mined_before: u64) -> u64 {
    subsidy_with(Ramp::brief(Network::Mainnet.chain_id()), height, mined_before)
}

/// Mined total with the brief's mainnet ramp.
#[must_use]
pub fn mined_through(height: u64) -> u64 {
    mined_through_with(Ramp::brief(Network::Mainnet.chain_id()), height)
}

/// The subsidy on a network with the brief's default genesis parameters (no ramp on the devnet).
/// Consensus code uses [`subsidy_with`] and the parameters stored at genesis.
#[must_use]
pub fn subsidy_on(chain_id: u32, height: u64, mined_before: u64) -> u64 {
    subsidy_with(Ramp::brief(chain_id), height, mined_before)
}

/// Total mined by the end of block `height` on a network with the brief's default parameters.
#[must_use]
pub fn mined_through_on(chain_id: u32, height: u64) -> u64 {
    mined_through_with(Ramp::brief(chain_id), height)
}

/// How one block's subsidy and fees are allocated (§6.12). The round share pool is paid in the
/// next block to the certified shares of this round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Allocation {
    /// Block subsidy B.
    pub subsidy: u64,
    /// Development Fund: 10% of B during the launch fund, 5% afterwards (ADR 0099).
    pub dev_fund: u64,
    /// Permanent part of `dev_fund` (5% of B), the only part split between operations and
    /// vesting (ADR 0087); the rest of `dev_fund` goes wholly to the operations account.
    pub dev_fund_base: u64,
    /// Rounding remainders of the split of M and of the fees, credited to the operations account (ADR 0140: the miners hold 90% and no other pool exists).
    pub dust: u64,
    /// Block winner: 30% of M plus 50% of fees.
    pub winner: u64,
    /// Round share pool: 70% of M, deferred to block h+1.
    pub round_pool: u64,
    /// Burned fees (50%).
    pub fee_burn: u64,
}

impl Allocation {
    /// Sum of every bucket; equals subsidy + fees exactly.
    #[must_use]
    pub fn total(&self) -> u128 {
        u128::from(self.dev_fund)
            + u128::from(self.dust)
            + u128::from(self.winner)
            + u128::from(self.round_pool)
            + u128::from(self.fee_burn)
    }
}

fn bps(amount: u64, bps: u64) -> u64 {
    // amount × bps / 10,000 never exceeds amount when bps ≤ 10,000.
    u64::try_from(u128::from(amount) * u128::from(bps) / u128::from(BPS_DENOMINATOR)).unwrap_or(0)
}

/// Development Fund share of the subsidy of block `height`, in basis points (ADR 0099).
#[must_use]
pub fn dev_fund_bps_at(params: &TokenomicsParams, height: u64) -> u64 {
    if height >= 1 && height <= params.launch_fund_blocks {
        u64::from(params.launch_dev_fund_bps)
    } else {
        u64::from(params.dev_fund_bps)
    }
}

/// Allocates subsidy B and the fees of block `height` (§6.12, ADR 0099): the Development Fund
/// share depends on the height and the miner portion M is the rest (90% at the 10% rate, ADR 0140).
/// Rounding remainders go to the operations account.
#[must_use]
pub fn allocate(params: &TokenomicsParams, height: u64, subsidy: u64, fees: u64) -> Allocation {
    let dev_fund = bps(subsidy, dev_fund_bps_at(params, height));
    let dev_fund_base = bps(subsidy, u64::from(params.dev_fund_bps)).min(dev_fund);
    let m = subsidy - dev_fund;
    let winner_m = bps(m, WINNER_BPS_OF_M);
    let round_pool = bps(m, ROUND_POOL_BPS_OF_M);
    let m_remainder = m - winner_m - round_pool;
    let fee_burn = bps(fees, FEE_BURN_BPS);
    let fee_winner = bps(fees, BPS_DENOMINATOR - FEE_BURN_BPS);
    let fee_remainder = fees - fee_burn - fee_winner;
    Allocation {
        subsidy,
        dev_fund,
        dev_fund_base,
        dust: m_remainder + fee_remainder,
        winner: winner_m + fee_winner,
        round_pool,
        fee_burn,
    }
}

/// Payout of a round pool in block h+1 (§6.12, B.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundPayout {
    /// Amount paid to each certified share.
    pub per_share: u64,
    /// Amount carried into the next round pool (ADR 0140 amended): the rounding remainder, or the whole pool when the round has no paid share.
    /// It stays with the miners; nothing of it goes to the Development Fund.
    pub carry: u64,
}

/// Each paid share receives floor(pool / max(`paid_count`, `SHARE_POOL_SLOTS`)) (ADR 0168); everything not paid (the rounding remainder
/// and the slots that were not filled) is carried into the next round pool and stays with the miners.
/// A block that lists only its builder's own shares therefore pays each of them no more than an honest block would, so omitting the
/// shares of others gains nothing. With no paid share the whole pool is carried.
#[must_use]
pub fn round_payout(round_pool: u64, paid_count: Option<u16>) -> RoundPayout {
    match paid_count {
        Some(n) if n > 0 => {
            let divisor = u64::from(n).max(SHARE_POOL_SLOTS);
            let per_share = round_pool / divisor;
            RoundPayout { per_share, carry: round_pool - per_share * u64::from(n) }
        }
        _ => RoundPayout { per_share: 0, carry: round_pool },
    }
}

// ---------------------------------------------------------------------------------------------
// Reward maturity (brief B, ADR 0087)
// ---------------------------------------------------------------------------------------------

/// Rewards not yet mature for a transaction in block `height`: Σ amount over the credits with
/// credit height + 720 > `height`. A reward credited in block c is spendable from block c + 720.
#[must_use]
pub fn immature(maturing: &Maturing, height: u64) -> u64 {
    let sum: u128 = maturing
        .credits
        .iter()
        .filter(|c| c.height.saturating_add(REWARD_MATURITY_BLOCKS) > height)
        .map(|c| u128::from(c.amount))
        .sum();
    u64::try_from(sum).unwrap_or(u64::MAX)
}

// ---------------------------------------------------------------------------------------------
// Founder share (brief C, ADR 0087)
// ---------------------------------------------------------------------------------------------

/// Splits a Development Fund credit into (operations, vesting): vesting = floor(credit × (10,000 −
/// `operations_bps`) / 10,000), operations = the rest (0.3 / 0.2 SWNM of 0.5 SWNM in era 0).
#[must_use]
pub fn founder_split(dev_fund: u64, operations_bps: u16) -> (u64, u64) {
    let vesting = bps(dev_fund, BPS_DENOMINATOR.saturating_sub(u64::from(operations_bps)));
    (dev_fund - vesting, vesting)
}

/// (operations, vesting) of a block's Development Fund credit (ADR 0099): the permanent part
/// follows the operations/vesting split; the launch-fund part is added to operations.
#[must_use]
pub fn founder_shares(params: &TokenomicsParams, allocation: &Allocation) -> (u64, u64) {
    let (_, vesting) = founder_split(allocation.dev_fund_base, params.founder_operations_bps);
    (allocation.dev_fund - vesting, vesting)
}

/// v(h): the vesting part of block h's Development Fund credit, a pure function of the height.
#[must_use]
pub fn founder_vesting_credit(params: &TokenomicsParams, height: u64) -> u64 {
    let b = subsidy_at(Ramp::of(params), height);
    founder_shares(params, &allocate(params, height, b, 0)).1
}

/// Advances the rolling vesting from the end of block h − 1 to the end of block h (see
/// [`FounderVesting`]): every weight drops by one, v(h − D) leaves the window, v(h) enters with
/// weight D. Returns `None` on an arithmetic inconsistency (corrupt state).
#[must_use]
pub fn advance_founder_vesting(fv: &FounderVesting, params: &TokenomicsParams, height: u64) -> Option<FounderVesting> {
    let d = params.founder_vesting_blocks;
    let mut next = *fv;
    next.weight = next.weight.checked_sub(u128::from(next.window_amount))?;
    if d > 0 && height > d {
        next.window_amount = next.window_amount.checked_sub(founder_vesting_credit(params, height - d))?;
    }
    let v = founder_vesting_credit(params, height);
    if d > 0 {
        next.window_amount = next.window_amount.checked_add(v)?;
        next.weight = next.weight.checked_add(u128::from(v) * u128::from(d))?;
    }
    Some(next)
}

/// Founder coins still locked at the state's height: floor(weight / D).
#[must_use]
pub fn founder_locked(fv: &FounderVesting, params: &TokenomicsParams) -> u64 {
    if params.founder_vesting_blocks == 0 {
        return 0;
    }
    u64::try_from(fv.weight / u128::from(params.founder_vesting_blocks)).unwrap_or(u64::MAX)
}

/// What `DEV_FUND_VESTING` may not spend outside `SponsorTable`: the locked coins not yet
/// consumed by sponsorships, max(0, locked − sponsored).
#[must_use]
pub fn founder_reserved(fv: &FounderVesting, params: &TokenomicsParams) -> u64 {
    founder_locked(fv, params).saturating_sub(fv.sponsored)
}

/// Reference schedule by direct summation (for tests and dashboards): (credited, locked) at the
/// end of block `height`, Σ v(h') and Σ floor-free v(h') × max(0, h' + D − h) / D.
#[must_use]
pub fn founder_vesting_reference(params: &TokenomicsParams, height: u64) -> (u64, u64) {
    let d = params.founder_vesting_blocks;
    let mut credited: u128 = 0;
    let mut weight: u128 = 0;
    for h in 1..=height {
        let v = u128::from(founder_vesting_credit(params, h));
        credited += v;
        if d > 0 && h + d > height {
            weight += v * u128::from(h + d - height);
        }
    }
    let locked = if d == 0 { 0 } else { weight / u128::from(d) };
    (u64::try_from(credited).unwrap_or(u64::MAX), u64::try_from(locked).unwrap_or(u64::MAX))
}

// ---------------------------------------------------------------------------------------------
// Testnet program (brief F, ADR 0087)
// ---------------------------------------------------------------------------------------------

/// locked(h) = floor(allocation × `locked_bps` × max(0, start + duration − h) / (10,000 × duration)).
/// For testnet payouts this is floor(payout × 9 × max(0, 131,400 − h) / 1,314,000): 90% vests
/// linearly over 131,400 blocks (brief F.4).
#[must_use]
pub fn locked(vesting: &Vesting, height: u64) -> u64 {
    if vesting.duration_blocks == 0 {
        return 0;
    }
    let end = vesting.start_height.saturating_add(vesting.duration_blocks);
    let remaining = end.saturating_sub(height).min(vesting.duration_blocks);
    let num = u128::from(vesting.allocation) * u128::from(vesting.locked_bps_at_start) * u128::from(remaining);
    let den = u128::from(BPS_DENOMINATOR) * u128::from(vesting.duration_blocks);
    u64::try_from(num / den).unwrap_or(vesting.allocation)
}

/// spendable = balance − locked(h).
#[must_use]
pub fn spendable(balance: u64, vesting: Option<&Vesting>, height: u64) -> u64 {
    balance.saturating_sub(vesting.map_or(0, |v| locked(v, height)))
}

/// Loyalty period of a reward credited in block h: Some(i) for 7,200 × i < h ≤ 7,200 × (i + 1)
/// within the first 64,800 blocks (brief F.5).
#[must_use]
pub fn loyalty_period(height: u64) -> Option<u32> {
    if height == 0 || height > LOYALTY_WINDOW_BLOCKS {
        return None;
    }
    u32::try_from((height - 1) / LOYALTY_PERIOD_BLOCKS).ok()
}

/// Loyalty bonus earned by a participant: 25% of the payout when the address earned in at least
/// 6 of the 9 periods, else zero (brief F.5).
#[must_use]
pub fn loyalty_bonus(participant: &TestnetParticipant) -> u64 {
    if participant.periods.count_ones() >= LOYALTY_MIN_PERIODS { bps(participant.payout, LOYALTY_BONUS_BPS) } else { 0 }
}

/// Part of a loyalty bonus still locked for a transaction in block h: it is minted at the end of
/// block 64,800 and vests linearly over the next 64,800 blocks.
#[must_use]
pub fn loyalty_locked(bonus: u64, height: u64) -> u64 {
    let end = LOYALTY_WINDOW_BLOCKS + LOYALTY_PAYOUT_BLOCKS;
    let remaining = end.saturating_sub(height).min(LOYALTY_PAYOUT_BLOCKS);
    u64::try_from(u128::from(bonus) * u128::from(remaining) / u128::from(LOYALTY_PAYOUT_BLOCKS)).unwrap_or(bonus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use proptest::prelude::*;
    use swanomaly_primitives::params::{
        CYGNETS_PER_SWNM, FOUNDER_VESTING_BLOCKS, LOYALTY_BONUS_MAX, MAX_PAID_SHARES, MAX_SUPPLY, SHARE_HASH_OFFSET,
        SHARE_RARITY_OFFSET, SLOW_START_BLOCKS, SPONSOR_BURN_BPS, SPONSOR_CAP_TABLE_BPS, SPONSOR_CAP_TOTAL_BPS,
        TESTNET_ALLOCATION, TESTNET_CONVERSION_CAP, VESTING_DURATION_BLOCKS, VESTING_LOCKED_BPS,
    };
    use swanomaly_primitives::state::MaturingCredit;

    const SWNM: u64 = CYGNETS_PER_SWNM;
    /// Founder coins of year 1 usable outside sponsorships, per thousand.
    const YEAR1_USABLE_PERMILLE: u64 = 899;

    fn main_ramp() -> Ramp {
        Ramp::brief(Network::Mainnet.chain_id())
    }

    fn mainnet() -> TokenomicsParams {
        TokenomicsParams::brief_defaults(Network::Mainnet)
    }

    #[test]
    fn spec_example_era_0() {
        // ADR 0128 and ADR 0140: 10% for life, no other pool: 1.0 / 2.7 / 6.3 SWNM.
        let a = allocate(&mainnet(), 131_401, 10 * SWNM, 0);
        assert_eq!((a.dev_fund, a.dev_fund_base), (SWNM, SWNM));
        assert_eq!(a.dust, 0);
        assert_eq!(a.winner, 270_000_000);
        assert_eq!(a.round_pool, 630_000_000);
        assert_eq!(a.total(), u128::from(10 * SWNM));
        // 80% free on the operations account, 20% vesting.
        assert_eq!(founder_shares(&mainnet(), &a), (80_000_000, 20_000_000));
    }

    #[test]
    fn launch_fund_covers_blocks_1_to_131_400() {
        // ADR 0099 and ADR 0128: the launch rate (10%) equals the permanent rate (10% for life),
        // so the launch window changes nothing: 1.0 / 2.7 / 6.3 SWNM before and after it.
        let p = mainnet();
        for h in [21_600, 131_399, 131_400, 131_401, 400_000] {
            let a = allocate(&p, h, 10 * SWNM, 0);
            assert_eq!((a.dev_fund, a.dev_fund_base), (SWNM, SWNM), "h={h}");
            assert_eq!((a.dust, a.winner, a.round_pool), (0, 270_000_000, 630_000_000));
            assert_eq!(a.total(), u128::from(10 * SWNM));
            // 0.8 SWNM spendable (80% of the fund), 0.2 vesting.
            assert_eq!(founder_shares(&p, &a), (80_000_000, 20_000_000));
        }
        assert_eq!(dev_fund_bps_at(&p, 1), 1_000);
        assert_eq!(dev_fund_bps_at(&p, 131_401), 1_000);
        // Per day after the slow start, for life: 576 spendable and 144 vesting for the
        // founder, 6,480 for miners.
        let day = |h: u64| {
            let a = allocate(&p, h, 10 * SWNM, 0);
            let (ops, vest) = founder_shares(&p, &a);
            (ops * 720, vest * 720, (a.winner + a.round_pool) * 720)
        };
        assert_eq!(day(21_600), (576 * SWNM, 144 * SWNM, 6_480 * SWNM));
        assert_eq!(day(131_401), (576 * SWNM, 144 * SWNM, 6_480 * SWNM));
        // A genesis without a launch window pays the same rate from block 1.
        let none = TokenomicsParams { launch_fund_blocks: 0, ..p };
        assert_eq!(dev_fund_bps_at(&none, 1), 1_000);
        assert_eq!(founder_vesting_credit(&none, 50_000), founder_vesting_credit(&p, 50_000));
    }

    #[test]
    fn shares_match_the_brief() {
        // Brief A.3: shares are 64 times easier than a block (2 bits of hash plus 4 bits of
        // rarity = 6 bits), at most 128 paid per round (ADR 0139), equal payout per share.
        assert_eq!(1u64 << ((SHARE_HASH_OFFSET + SHARE_RARITY_OFFSET) / swanomaly_primitives::params::BIT_UNIT), 64);
        assert_eq!(MAX_PAID_SHARES, 128);
        let p = round_payout(651_000_000, Some(64));
        assert_eq!(p.per_share * 64 + p.carry, 651_000_000);
        // Brief A.5: sponsorships burn 50%, at most 10% per table and 40% in total.
        assert_eq!((SPONSOR_BURN_BPS, SPONSOR_CAP_TABLE_BPS, SPONSOR_CAP_TOTAL_BPS), (5_000, 500, 4_000));
    }

    #[test]
    fn slow_start_ramps_from_three_quarters_to_full() {
        assert_eq!(scheduled_subsidy(0), 0, "genesis creates no subsidy (ADR 0005)");
        // floor(10^9 × (64,800 + h) / 86,400).
        assert_eq!(scheduled_subsidy(1), 750_011_574);
        assert_eq!(scheduled_subsidy(10_800), 875_000_000);
        assert_eq!(scheduled_subsidy(21_599), 999_988_425);
        assert_eq!(scheduled_subsidy(21_600), 10 * SWNM);
        for h in [1u64, 7, 27, 1_000, 21_599] {
            assert_eq!(u128::from(scheduled_subsidy(h)), 1_000_000_000u128 * u128::from(64_800 + h) / 86_400, "h={h}");
        }
        assert_eq!(scheduled_subsidy(999_999), 10 * SWNM);
        assert_eq!(scheduled_subsidy(1_000_000), 5 * SWNM);
        assert_eq!(scheduled_subsidy(2_000_000), 250_000_000);
        assert_eq!(scheduled_subsidy(64_000_000), 0);
        assert_eq!(scheduled_subsidy(u64::MAX), 0);
    }

    #[test]
    fn unemitted_coins_match_the_brief_and_the_loop() {
        // Brief A.6 (ADR 0115): "about 27,000 SWNM". Exactly 26,998.750104 SWNM.
        let lost: u64 = (1..SLOW_START_BLOCKS).map(|h| INITIAL_SUBSIDY - scheduled_subsidy(h)).sum();
        assert_eq!(unemitted(main_ramp()), lost);
        assert_eq!(lost, 2_699_875_010_400);
        assert_eq!(mining_ceiling(main_ramp()), MINING_CAP - lost);
        assert_eq!(unemitted(Ramp::brief(Network::Devnet.chain_id())), 0);
    }

    #[test]
    fn cap_still_holds_exact_integer_proof() {
        // ADR 0087, cap argument. For every h: mined_with_ramp(h) = min(ceiling, Σ scheduled) and
        // Σ_{1..h} scheduled_with_ramp = Σ_{1..h} scheduled_without_ramp − unemitted for h ≥ R − 1,
        // so the ramped chain reaches its ceiling at the same block as the unramped one, with the
        // same final partial subsidy, and mints exactly MINING_CAP − unemitted. Adding the testnet
        // ceiling gives at most MAX_SUPPLY − unemitted < 20,000,000 SWNM.
        let ramp = main_ramp();
        let flat = Ramp { blocks: 0, initial_bps: 0 };
        let lost = unemitted(ramp);
        for h in [21_599u64, 21_600, 999_999, 1_000_000, 5_999_999, 6_720_062] {
            assert_eq!(mined_through_with(ramp, h) + lost, mined_through_with(flat, h), "h={h}");
        }
        assert_eq!(mined_through(21_599), 21_599 * 10 * SWNM - lost);
        assert_eq!(mined_through(6_720_062), mining_ceiling(ramp) - 15_625_000);
        assert_eq!(subsidy(6_720_063, mined_through(6_720_062)), 15_625_000, "last subsidy, a full era-6 one");
        assert_eq!(mined_through(6_720_063), mining_ceiling(ramp));
        assert_eq!(subsidy(6_720_064, mined_through(6_720_063)), 0);
        assert_eq!(mined_through(u64::MAX), mining_ceiling(ramp));
        assert_eq!(mined_through_with(flat, 6_720_063), MINING_CAP);
        let max_total = u128::from(mined_through(u64::MAX)) + u128::from(TESTNET_ALLOCATION);
        assert_eq!(max_total, u128::from(MAX_SUPPLY) - u128::from(lost));
        assert!(max_total <= u128::from(MAX_SUPPLY));
    }

    #[test]
    fn incremental_matches_closed_form_around_boundaries() {
        for ramp in [main_ramp(), Ramp { blocks: 0, initial_bps: 0 }, Ramp { blocks: 1_001, initial_bps: 3_333 }] {
            for start in [0u64, 990, 21_580, 999_990, 1_999_990, 5_999_990, 6_720_050] {
                let mut mined = mined_through_with(ramp, start);
                for h in start + 1..start + 30 {
                    mined += subsidy_with(ramp, h, mined);
                    assert_eq!(mined, mined_through_with(ramp, h), "h={h}");
                }
            }
        }
    }

    #[test]
    fn ramp_sum_matches_the_loop() {
        for ramp in [main_ramp(), Ramp { blocks: 977, initial_bps: 1 }, Ramp { blocks: 2, initial_bps: 10_000 }] {
            let mut total = 0u64;
            for h in 1..ramp.blocks {
                total += scheduled_with(ramp, h);
                if h % 997 == 0 || h + 1 == ramp.blocks {
                    assert_eq!(mined_through_with(ramp, h), total, "h={h}");
                }
            }
        }
    }

    #[test]
    fn devnet_has_no_slow_start() {
        let dev = Network::Devnet.chain_id();
        let main = Network::Mainnet.chain_id();
        assert_eq!(subsidy_on(dev, 1, 0), 10 * SWNM);
        assert_eq!(subsidy_on(main, 1, 0), 750_011_574);
        assert_eq!(mined_through_on(dev, 999_999), 9_999_990 * SWNM);
        assert_eq!(mined_through_on(dev, 6_720_063), MINING_CAP);
    }

    #[test]
    fn a_round_without_paid_share_carries_the_pool_into_the_next_round() {
        assert_eq!(round_payout(651_000_000, None), RoundPayout { per_share: 0, carry: 651_000_000 });
        assert_eq!(round_payout(651_000_000, Some(0)).carry, 651_000_000);
        let p = round_payout(651_000_000, Some(512));
        assert_eq!(p.per_share, 1_271_484);
        assert_eq!(p.per_share * 512 + p.carry, 651_000_000);
    }

    #[test]
    fn a_share_is_paid_at_most_the_pool_over_the_slots_whatever_the_block_lists() {
        // ADR 0168: with fewer shares than slots the unfilled slots are carried, so a builder that lists only his own share
        // gets pool / 64 for it, the same as an honest block that lists all 64, and the rest goes to the next pool.
        let pool = 651_000_000u64;
        assert_eq!(SHARE_POOL_SLOTS, 64);
        let lone = round_payout(pool, Some(1));
        assert_eq!(lone.per_share, pool / 64);
        assert_eq!(lone.carry, pool - pool / 64);
        let honest = round_payout(pool, Some(64));
        assert_eq!(honest.per_share, lone.per_share, "omitting the shares of others gains nothing per share");
        // Above the slots the pool is split as before.
        let many = round_payout(pool, Some(100));
        assert_eq!(many.per_share, pool / 100);
        assert_eq!(many.per_share * 100 + many.carry, pool);
        // A share can never be paid more than a slot, so a block cannot take more than its listed shares times a slot.
        for n in 1..=128u16 {
            let p = round_payout(pool, Some(n));
            assert!(p.per_share <= pool / 64);
            assert_eq!(p.per_share * u64::from(n) + p.carry, pool);
        }
    }

    #[test]
    fn rewards_mature_after_720_blocks() {
        let m = Maturing {
            credits: vec![MaturingCredit { height: 100, amount: 7 }, MaturingCredit { height: 101, amount: 5 }],
        };
        assert_eq!(immature(&m, 100), 12);
        assert_eq!(immature(&m, 819), 12, "maturity − 1");
        assert_eq!(immature(&m, 820), 5, "maturity of the first credit");
        assert_eq!(immature(&m, 821), 0);
        assert_eq!(immature(&Maturing::default(), 0), 0);
    }

    #[test]
    fn founder_split_is_sixty_forty() {
        assert_eq!(founder_split(SWNM / 2, 6_000), (30_000_000, 20_000_000));
        assert_eq!(founder_split(7, 6_000), (5, 2), "rounding favours operations");
        assert_eq!(founder_split(SWNM, 10_000), (SWNM, 0));
        let p = mainnet();
        assert_eq!(founder_vesting_credit(&p, 21_600), 20_000_000);
        assert_eq!(founder_vesting_credit(&p, 1), 15_000_231);
    }

    /// Runs the incremental vesting to `height` and checks it against direct summation at the
    /// given checkpoints.
    fn vesting_run(p: &TokenomicsParams, checkpoints: &[u64]) -> alloc::vec::Vec<(u64, u64, u64)> {
        let mut fv = FounderVesting::default();
        let mut credited: u64 = 0;
        let mut out = alloc::vec::Vec::new();
        let last = *checkpoints.last().unwrap();
        for h in 1..=last {
            fv = advance_founder_vesting(&fv, p, h).unwrap();
            credited += founder_vesting_credit(p, h);
            if checkpoints.contains(&h) {
                out.push((h, credited, founder_locked(&fv, p)));
            }
        }
        out
    }

    #[test]
    fn founder_vesting_at_21600_262800_525600() {
        // Brief C.8. Spendable amounts after blocks 21,600 / 262,800 / 525,600: the operations
        // account holds 80% of every Development Fund credit (ADR 0128; mature after 720 blocks); the
        // vesting account unlocks linearly over 262,800 blocks per credit.
        let p = mainnet();
        let rows = vesting_run(&p, &[21_600, 262_800, 525_600]);
        for &(h, credited, locked) in &rows {
            assert_eq!(founder_vesting_reference(&p, h), (credited, locked), "closed form = direct sum at h={h}");
        }
        // Block 21,600: the ramp (75% → 100%, ADR 0115) credited 0.875 × 0.4 SWNM a block on average; little has vested.
        let (_, c1, l1) = rows[0];
        assert_eq!(c1, 378_002_489_600, "3,780.02 SWNM credited");
        assert_eq!(c1 - l1, 14_793_903_679, "147.94 SWNM vested");
        // Block 262,800: the first credit has fully vested; about half of the year's coins.
        let (_, c2, l2) = rows[1];
        assert_eq!(c2, 5_202_002_489_600, "52,020.02 SWNM credited");
        assert_eq!(c2 - l2, 2_575_471_942_079, "25,754.72 SWNM vested (49%)");
        // Year 1 usable outside sponsorships (brief J.3): everything paid to operations,
        // launch fund included, plus what has vested.
        let ops: u64 = (1..=262_800u64)
            .map(|h| {
                let b = subsidy_at(Ramp::of(&p), h);
                founder_shares(&p, &allocate(&p, h, b, 0)).0
            })
            .sum();
        assert_eq!((ops + c2 - l2) * 1_000 / (ops + c2), YEAR1_USABLE_PERMILLE);
        // Block 525,600: every credit of year 1 has vested; only year-2 credits are locked, and a
        // full window of constant credits holds v × (D + 1) / 2: steady state, the unlock per
        // block equals the vesting inflow per block.
        let (_, c3, l3) = rows[2];
        assert_eq!(c3, 10_458_002_489_600);
        assert_eq!(l3, 20_000_000 * (FOUNDER_VESTING_BLOCKS + 1) / 2);
    }

    #[test]
    fn founder_vesting_window_with_short_d() {
        let p = TokenomicsParams { founder_vesting_blocks: 50, ..mainnet() };
        let rows = vesting_run(&p, &[1, 49, 50, 51, 120]);
        for &(h, credited, locked) in &rows {
            assert_eq!(founder_vesting_reference(&p, h), (credited, locked), "h={h}");
        }
        let none = TokenomicsParams { founder_vesting_blocks: 0, ..mainnet() };
        assert_eq!(founder_locked(&advance_founder_vesting(&FounderVesting::default(), &none, 1).unwrap(), &none), 0);
    }

    #[test]
    fn sponsorships_consume_locked_founder_coins_first() {
        let p = TokenomicsParams { founder_vesting_blocks: 100, ..mainnet() };
        let fv = FounderVesting { window_amount: 100, weight: 100 * 100, sponsored: 30 };
        assert_eq!(founder_locked(&fv, &p), 100);
        assert_eq!(founder_reserved(&fv, &p), 70);
        let half = FounderVesting { weight: 100 * 50, ..fv };
        assert_eq!(founder_reserved(&half, &p), 20);
        assert_eq!(founder_reserved(&FounderVesting { sponsored: 200, ..fv }, &p), 0);
    }

    #[test]
    fn testnet_payout_vests_ten_ninety() {
        let v = Vesting {
            allocation: 1_000 * SWNM,
            start_height: 0,
            locked_bps_at_start: VESTING_LOCKED_BPS,
            duration_blocks: VESTING_DURATION_BLOCKS,
        };
        assert_eq!(locked(&v, 0), 900 * SWNM, "90% vests (brief F.4)");
        assert_eq!(locked(&v, 65_700), 450 * SWNM);
        assert_eq!(locked(&v, 131_400), 0);
        for h in [0u64, 1, 720, 65_700, 131_399, 131_400, 200_000] {
            let spec = u128::from(v.allocation) * 9 * u128::from(131_400u64.saturating_sub(h)) / 1_314_000;
            assert_eq!(u128::from(locked(&v, h)), spec, "h={h}");
        }
        assert_eq!(spendable(1_000 * SWNM, Some(&v), 131_400), 1_000 * SWNM);
    }

    #[test]
    fn loyalty_rules() {
        assert_eq!(loyalty_period(0), None);
        assert_eq!(loyalty_period(1), Some(0));
        assert_eq!(loyalty_period(7_200), Some(0));
        assert_eq!(loyalty_period(7_201), Some(1));
        assert_eq!(loyalty_period(64_800), Some(8));
        assert_eq!(loyalty_period(64_801), None);
        let five = TestnetParticipant { payout: 400 * SWNM, periods: 0b1_0101_0101 & 0b1_1111, bonus: 0 };
        assert_eq!(five.periods.count_ones(), 3);
        assert_eq!(loyalty_bonus(&five), 0);
        let six = TestnetParticipant { periods: 0b1_0101_0111, ..five };
        assert_eq!(six.periods.count_ones(), 6);
        assert_eq!(loyalty_bonus(&six), 100 * SWNM, "+25%");
        assert_eq!(bps(TESTNET_CONVERSION_CAP, LOYALTY_BONUS_BPS), LOYALTY_BONUS_MAX);
        assert_eq!(loyalty_locked(100 * SWNM, 64_800), 100 * SWNM);
        assert_eq!(loyalty_locked(100 * SWNM, 97_200), 50 * SWNM);
        assert_eq!(loyalty_locked(100 * SWNM, 129_600), 0);
        assert_eq!(loyalty_locked(100 * SWNM, 10), 100 * SWNM);
    }

    proptest! {
        #[test]
        fn allocation_conserves_value(h in 1u64..400_000, b in 0u64..=10 * SWNM, fees in 0u64..1_000_000_000_000) {
            let a = allocate(&mainnet(), h, b, fees);
            prop_assert_eq!(a.total(), u128::from(b) + u128::from(fees));
            // ADR 0128: 10% for life.
            prop_assert_eq!(a.dev_fund, b * 1_000 / 10_000);
            prop_assert_eq!(a.dev_fund_base, b * 1_000 / 10_000);
        }

        #[test]
        fn round_payout_conserves_value(pool in 0u64..10 * SWNM, n in 1u16..=512) {
            let p = round_payout(pool, Some(n));
            prop_assert_eq!(p.per_share * u64::from(n) + p.carry, pool);
            // ADR 0168: the divisor is max(n, SHARE_POOL_SLOTS); what is not paid is carried.
            let divisor = u64::from(n).max(SHARE_POOL_SLOTS);
            prop_assert_eq!(p.per_share, pool / divisor);
            prop_assert!(p.per_share <= pool / SHARE_POOL_SLOTS);
            prop_assert_eq!(p.carry, pool % divisor + p.per_share * (divisor - u64::from(n)));
        }

        #[test]
        fn subsidy_never_exceeds_cap(h in 0u64..10_000_000) {
            let before = mined_through(h.saturating_sub(1));
            prop_assert!(before + subsidy(h, before) <= mining_ceiling(main_ramp()));
        }

        #[test]
        fn floor_sum_matches_loop(n in 0u64..300, m in 1u64..10_000, a in 0u64..100_000, b in 0u64..100_000) {
            let direct: u128 = (0..n).map(|i| (u128::from(a) * u128::from(i) + u128::from(b)) / u128::from(m)).sum();
            prop_assert_eq!(floor_sum(n.into(), m.into(), a.into(), b.into()), direct);
        }

        #[test]
        fn a_spent_reward_is_never_orphaned(earn in 1u64..1_000_000, wait in 0u64..2_000, extra in 0u64..2_000, depth in 0u64..=720) {
            // Brief B.3: a reward earned in block c is spendable from block c + 720. If it is spent
            // in block s ≥ c + 720 and the tip is t ≥ s, a reorganisation of depth d ≤ 720 replaces
            // blocks t − d + 1 ..= t. If it removed block c it would also remove block s.
            let spend = earn + REWARD_MATURITY_BLOCKS + wait;
            let tip = spend + extra;
            let first_replaced = tip + 1 - depth.min(tip);
            if earn >= first_replaced {
                prop_assert!(spend >= first_replaced);
            }
            prop_assert!(earn < first_replaced || depth > tip - earn);
        }
    }
}
