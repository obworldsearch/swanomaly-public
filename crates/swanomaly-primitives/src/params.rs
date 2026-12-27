//! Parameter reference (Appendix A).
//!
//! Every number the build needs, in one place. Values marked **consensus** change only through
//! a hard fork and a new spec version approved by the founder (§0, §6.20). Amounts are in
//! cygnets; difficulty and rarity are in bit units (1/65,536 bit); times are in seconds.

// ---------------------------------------------------------------------------------------------
// A.1 Chain and units
// ---------------------------------------------------------------------------------------------

/// Consensus. 1 SWNM = 10^8 cygnets (§6.1).
pub const CYGNETS_PER_SWNM: u64 = 100_000_000;
/// Consensus. Address version byte (§6.3).
pub const ADDRESS_VERSION: u8 = 0x00;
/// Consensus. Version byte of an address derived from a hybrid Ed25519 + ML-DSA-65 key (ADR 0134).
pub const ADDRESS_VERSION_HYBRID: u8 = 0x01;
/// Consensus. Address payload length after the version byte (§6.3).
pub const ADDRESS_PAYLOAD_LEN: usize = 20;
/// Consensus. Full address length: version byte plus payload (B.3).
pub const ADDRESS_LEN: usize = 21;
/// Consensus. Protocol version at genesis (§6.4). Every header carries it and validation accepts no other, and the genesis header carries it,
/// so the genesis hash differs too. 2: the share rule of ADR 0177; programs of version 1 must not take part (their blocks are refused,
/// and they answer the handshake with another genesis).
pub const PROTOCOL_VERSION: u32 = 2;
/// Consensus. Target block interval T (§6.1).
pub const TARGET_BLOCK_TIME: u64 = 120;
/// Consensus. Maximum serialised block size in bytes (§6.10).
pub const MAX_BLOCK_SIZE: usize = 2_000_000;
/// Consensus. Maximum Transfer memo length in bytes (§6.13).
pub const MEMO_MAX: usize = 64;
/// Derived. Blocks per day at the target interval (Appendix A units).
pub const BLOCKS_PER_DAY: u64 = 720;

// ---------------------------------------------------------------------------------------------
// A.2 Difficulty and lottery
// ---------------------------------------------------------------------------------------------

/// Consensus. Bit units per bit: difficulty and rarity are fixed point with 16 fractional bits.
pub const BIT_UNIT: i64 = 65_536;
/// Consensus. ASERT half-life τ (§6.8).
pub const ASERT_HALF_LIFE: i64 = 3_600;
/// Consensus. Minimum total difficulty `L_MIN` = 12 bits (§6.8).
pub const L_MIN: i64 = 786_432;
/// Consensus. Maximum total difficulty `L_MAX` = 160 bits (§6.8).
pub const L_MAX: i64 = 10_485_760;
/// Consensus per table. Default `α_t` = 0.75 as Q16.16 (§6.8).
pub const ALPHA_DEFAULT_Q16: u32 = 49_152;
/// Consensus. Calibration step: 1/16 bit; b is rounded down to a multiple (§6.8).
pub const CAL_STEP: i64 = 4_096;
/// Consensus. `c_t` moves by floor(e / 32) (§6.8).
pub const C_T_DIVISOR: i64 = 32;
/// Consensus (DRAFT-0175). `c_t` is clamped to ±0 bits: the per-table correction is held at 0 (§6.8). It was ±4 bits, and the
/// logarithmic rule that moves it has a mean of −0.83 bit per block, so it rested at −4 bits whatever the calibration.
pub const C_T_CLAMP: i64 = 0;
/// Consensus (ADR 0118). The self-correcting work term `u_t` moves by floor((Δt − T) × 65,536 / (T × 64)) per block of its table.
pub const U_T_DIVISOR: i64 = 64;
/// Consensus (ADR 0118). `u_t` is clamped to ±4 bits before the terms are re-centred.
pub const U_T_CLAMP: i64 = 262_144;
/// Consensus (ADR 0118). The static work offset `w_t` of a registry entry is within ±8 bits and a multiple of `CAL_STEP`.
pub const WORK_OFFSET_MAX: i64 = 524_288;
/// Registry tooling (ADR 0118). Reference cost for the work offset: 10^7 cycles per attempt. Not read by consensus.
pub const WORK_REF_CYCLES: u64 = 10_000_000;
/// Consensus. Lower bound of Δt in the per-table correction (§6.8).
pub const DT_CLAMP_MIN: u64 = 1;
/// Consensus. Upper bound of Δt in the per-table correction (§6.8).
pub const DT_CLAMP_MAX: u64 = 720;
/// Consensus. Share rarity offset: shares use `Cal_t(b − 4 bits)` (§6.7).
pub const SHARE_RARITY_OFFSET: i64 = 4 * BIT_UNIT;
/// Consensus. Share hash offset: shares use `T_hash(L − b − 2 bits)` (§6.7).
pub const SHARE_HASH_OFFSET: i64 = 2 * BIT_UNIT;
/// Consensus. Maximum shares paid per round, lowest tickets first (§6.7). Every node replays each of them, so the cap is the
/// worst-case replay work of a block: 128 (ADR 0139, OPEN-2; it was 512 when a committee did the replay).
pub const MAX_PAID_SHARES: usize = 128;
/// Consensus (ADR 0177). The price divisor: a listed share is worth `pool / SHARE_POOL_SLOTS`, whatever the list holds. It must be at
/// least `MAX_PAID_SHARES`, or a long list would change the price; above it, the pool holds more reserve and each share takes less of it.
pub const SHARE_POOL_SLOTS: u64 = 1_024;
const _: () = assert!(SHARE_POOL_SLOTS >= MAX_PAID_SHARES as u64);
/// Consensus (ADR 0177), basis points. The part of a listed share's value paid to the builder of the block that lists it; the rest goes to
/// the miner of the share.
pub const SHARE_PRODUCER_BPS: u64 = 5_000;
/// Consensus. Number of ancestors hashed into the draw beacon (§6.5).
pub const BEACON_DEPTH: usize = 6;
/// Default. Checkpoints per attempt (§9.5).
pub const CHECKPOINTS_DEFAULT: usize = 64;
/// Framework rule. Maximum descriptor dimensions (§9.6).
pub const DESCRIPTOR_MAX: usize = 32;

// ---------------------------------------------------------------------------------------------
// A.3 Time rules
// ---------------------------------------------------------------------------------------------

/// Consensus. Median-time-past window (§6.9).
pub const MTP_WINDOW: usize = 11;
/// Consensus. Maximum header timestamp drift ahead of the node clock (§6.9; 300 s since ADR 0151, it was 900 s).
pub const MAX_FUTURE_DRIFT: u64 = 300;
/// Consensus (ADR 0151). First height at which the stall relief applies: a block whose timestamp is more than
/// [`STALL_RELIEF_GRACE`] after its parent's is mined at a lower difficulty. `u64::MAX` would mean the rule is not active.
/// The testnet runs it from height 1,618 (release 0.1.0-testnet.11, moved up from 2,000 on 2026-12-15: the chain was stalled at 1,617); a new mainnet genesis sets it to 1.
pub const STALL_RELIEF_ACTIVATION_HEIGHT: u64 = 1_618;
/// Consensus (ADR 0153). ASERT half-life of the MAINNET, in seconds. The testnet and the devnet keep [`ASERT_HALF_LIFE`] (3,600 s): their chains would fork.
pub const MAINNET_ASERT_HALF_LIFE: i64 = 1_200;
/// Consensus (ADR 0153, runbook D7). On the MAINNET the stall relief is active from the first block. The testnet keeps [`STALL_RELIEF_ACTIVATION_HEIGHT`].
pub const MAINNET_STALL_RELIEF_ACTIVATION_HEIGHT: u64 = 1;
/// Consensus (ADR 0165, option C, chosen by the founder on 2026-12-18). On the MAINNET the stall relief counts four times the excess waiting time: with the
/// half-life of 1,200 s, the difficulty asked of the next block then falls by one bit for every 300 s of waiting after the grace. The testnet and the devnet keep 1
/// (their chains would fork).
pub const MAINNET_STALL_RELIEF_SCALE: u64 = 4;
/// Consensus. First MAINNET height of the open lottery: from this height a block states `rarity_bits = 0`, every attempt whose score
/// is above zero counts, and the whole difficulty is on the ticket.
pub const MAINNET_OPEN_LOTTERY_HEIGHT: u64 = 300;
/// Consensus (ADR 0151). Seconds after the parent's timestamp before the stall relief starts. Rounds shorter than this behave
/// exactly as before, so the shares of a normal round all carry the same difficulty.
pub const STALL_RELIEF_GRACE: u64 = 600;
/// Consensus (ADR 0151). The relief grows in steps of this many seconds, so a template stays valid for a whole step and its
/// shares keep one difficulty for a minute.
pub const STALL_RELIEF_STEP: u64 = 60;
/// Policy. Recommended confirmations for exchanges (§6.9).
pub const RECOMMENDED_CONFIRMATIONS: u64 = 30;
/// Policy. Reorganisations deeper than this need operator confirmation (§6.9).
pub const DEEP_REORG_GUARD: u64 = 720;

// ---------------------------------------------------------------------------------------------
// A.4 Emission and rewards
// ---------------------------------------------------------------------------------------------

/// Consensus. Maximum supply: 20,000,000 SWNM, never exceeded (§6.11).
pub const MAX_SUPPLY: u64 = 20_000_000 * CYGNETS_PER_SWNM;
/// Consensus. Testnet program ceiling: conversion payouts minted at genesis plus loyalty bonuses
/// minted at block `LOYALTY_WINDOW_BLOCKS`, 1% of the supply (tokenomics brief F.1, ADR 0087).
/// Anything not earned or not claimed is never minted.
pub const TESTNET_ALLOCATION: u64 = 200_000 * CYGNETS_PER_SWNM;
/// Genesis parameter, default from the brief (F.3): at most this much SWNM is paid for testnet
/// mining; above it every participant is scaled down by the same factor (ADR 0087).
pub const TESTNET_CONVERSION_CAP: u64 = 160_000 * CYGNETS_PER_SWNM;
/// Genesis parameter, default 20 (ADR 0147, amending the brief's 4 of F.3): 20 tSWNM earn 1 SWNM.
pub const TESTNET_TSWNM_PER_SWNM: u64 = 20;
/// Consensus. Share of a testnet payout that vests linearly; the other 10% is paid at genesis with
/// the normal maturity (brief F.4, ADR 0087).
pub const VESTING_LOCKED_BPS: u16 = 9_000;
/// Consensus. Linear vesting of testnet payouts, in blocks (brief F.4, §6.11).
pub const VESTING_DURATION_BLOCKS: u64 = 131_400;
/// Consensus. Testnet loyalty bonus: 25% of the participant's payout (brief F.5).
pub const LOYALTY_BONUS_BPS: u64 = 2_500;
/// Consensus. All loyalty bonuses together never exceed 40,000 SWNM (brief F.5).
pub const LOYALTY_BONUS_MAX: u64 = 40_000 * CYGNETS_PER_SWNM;
/// Consensus. Length of one loyalty period: ten days (brief F.5).
pub const LOYALTY_PERIOD_BLOCKS: u64 = 7_200;
/// Consensus. Number of loyalty periods (brief F.5).
pub const LOYALTY_PERIODS: u64 = 9;
/// Consensus. Periods with mining rewards needed for the bonus (brief F.5).
pub const LOYALTY_MIN_PERIODS: u32 = 6;
/// Consensus. The bonus is computed at the end of this block, the last of the nine periods
/// (brief F.5).
pub const LOYALTY_WINDOW_BLOCKS: u64 = LOYALTY_PERIOD_BLOCKS * LOYALTY_PERIODS;
/// Consensus. A loyalty bonus vests linearly over this many blocks after it is computed (brief F.5).
pub const LOYALTY_PAYOUT_BLOCKS: u64 = 64_800;
/// Consensus. Coins created by mining (§6.11), before the slow start's unemitted coins are taken
/// off (ADR 0087).
pub const MINING_CAP: u64 = 19_800_000 * CYGNETS_PER_SWNM;
/// Consensus. Initial block subsidy: 10 SWNM (§6.11).
pub const INITIAL_SUBSIDY: u64 = 10 * CYGNETS_PER_SWNM;
/// Genesis parameter, default from the brief (A.6): the slow start ramps the subsidy over these
/// first blocks (30 days at 120 s), then the halving schedule applies (ADR 0087).
pub const SLOW_START_BLOCKS: u64 = 21_600;
/// Genesis parameter, default from the brief (A.6): the ramp starts at 75% of the subsidy and rises
/// linearly to 100% (ADR 0115, founder decision of 2026-11-30; it was 50% in ADR 0087).
pub const SLOW_START_INITIAL_BPS: u16 = 7_500;
/// Consensus. Every block reward and share payout matures after 720 blocks (24 hours), from
/// genesis (brief B.1, ADR 0087). Equal to `DEEP_REORG_GUARD`, so no automatic reorganisation
/// can orphan a spent reward.
pub const REWARD_MATURITY_BLOCKS: u64 = 720;
/// Genesis parameter, default from the brief (C.1): share of each Development Fund credit paid to
/// the public operations account (`DEV_FUND`), in basis points; the rest vests (ADR 0087).
pub const FOUNDER_OPERATIONS_BPS: u16 = 8_000;
/// Genesis parameter, default from the brief (C.2): the vesting part of each Development Fund
/// credit unlocks linearly over this many blocks from the block that earned it (ADR 0087).
pub const FOUNDER_VESTING_BLOCKS: u64 = 262_800;
/// Consensus (ADR 0158). The release of the unlocked vesting founder coins leaves this many cygnets on `DEV_FUND_VESTING`: the account must be able
/// to pay the fee of a policy replacement (a lost or exposed founder key) outside a sponsorship, and the fee is paid from the account itself.
pub const FOUNDER_RELEASE_KEEP: u64 = CYGNETS_PER_SWNM / 100;
/// Consensus. Blocks per era; the subsidy halves each era by exact right shift (§6.11).
pub const ERA_LENGTH: u64 = 1_000_000;
/// Consensus. Basis-point denominator.
pub const BPS_DENOMINATOR: u64 = 10_000;
/// Genesis parameter, default from the brief (A.2, C.9): permanent Development Fund share of the
/// subsidy (§6.12). This part keeps the operations/vesting split.
pub const DEV_FUND_BPS: u16 = 1_000;
/// Genesis parameter, default from the brief (C.9, ADR 0099): Development Fund share of the
/// subsidy during the launch fund. What exceeds [`DEV_FUND_BPS`] goes wholly to the operations
/// account.
pub const LAUNCH_DEV_FUND_BPS: u16 = 1_000;
/// Genesis parameter, default from the brief (C.9, ADR 0099): the launch fund covers blocks
/// 1..=131,400 (6 months at 120 s).
pub const LAUNCH_FUND_BLOCKS: u64 = 131_400;
/// Consensus. Block winner share of the miner portion M (§6.12).
pub const WINNER_BPS_OF_M: u64 = 3_000;
/// Consensus. Round share pool share of M, split equally per paid share (§6.12).
pub const ROUND_POOL_BPS_OF_M: u64 = 7_000;
/// Consensus. Share of transaction fees burned; the rest goes to the block winner (§6.12).
pub const FEE_BURN_BPS: u64 = 5_000;

// ---------------------------------------------------------------------------------------------
// A.5 Fees and mempool
// ---------------------------------------------------------------------------------------------

/// Consensus. Minimum fee per serialised transaction byte (§6.14).
pub const BASE_FEE_PER_BYTE: u64 = 10;
/// Policy. Minimum relay fee per byte (§6.14).
pub const MIN_RELAY_FEE_PER_BYTE: u64 = 10;
/// Policy. Mempool capacity in bytes (300 MB), evicted by fee rate (§6.14).
pub const MEMPOOL_MAX_BYTES: usize = 300_000_000;
/// Policy. Replace-by-fee minimum increase in percent (§6.14).
pub const RBF_MIN_INCREASE_PERCENT: u64 = 10;

// ---------------------------------------------------------------------------------------------
// A.6 Sponsorship and registry
// ---------------------------------------------------------------------------------------------

/// Consensus. Minimum sponsorship duration in blocks (§6.15).
pub const SPONSOR_DURATION_MIN: u32 = 720;
/// Consensus. Maximum sponsorship duration in blocks (§6.15).
pub const SPONSOR_DURATION_MAX: u32 = 262_800;
/// Consensus. Base price per weight-block P0 in cygnets (§6.15).
pub const SPONSOR_P0: u64 = 40_000;
/// Consensus. Price slope: price = P0 × (1 + 10 × s) (§6.15).
pub const SPONSOR_PRICE_SLOPE: u64 = 10;
/// Consensus. The sponsored weight of one table (what sponsors added, not its base weight) is at most 5% of total draw weight (§6.15, ADR 0171).
pub const SPONSOR_CAP_TABLE_BPS: u64 = 500;
/// Consensus. All sponsorships together at most 40% of total draw weight (§6.15).
pub const SPONSOR_CAP_TOTAL_BPS: u64 = 4_000;
/// Consensus. Share of a sponsorship burned at once (§6.15).
pub const SPONSOR_BURN_BPS: u64 = 5_000;
/// Consensus. Activation delay for registry additions, upgrades and weight changes (§6.16).
pub const REGISTRY_ACTIVATION_DELAY: u64 = 2_160;
/// Default. Base draw weight of a class S table (§9.11).
pub const BASE_WEIGHT_S: u32 = 100;
/// Default. Base draw weight of a class M table (§9.11).
pub const BASE_WEIGHT_M: u32 = 60;
/// Default. Base draw weight of a class L table (§9.11).
pub const BASE_WEIGHT_L: u32 = 25;
/// Governance. Minimum share of total base weight per family, in basis points (§9.11).
pub const FAMILY_WEIGHT_BAND_MIN_BPS: u64 = 200;
/// Governance. Maximum share of total base weight per family, in basis points (§9.11).
pub const FAMILY_WEIGHT_BAND_MAX_BPS: u64 = 800;
/// Governance. Minimum testnet time before a table activates, in days (§9.10).
pub const TESTNET_MIN_BEFORE_ACTIVATION_DAYS: u64 = 30;
/// Governance. Minimum notice before a hard fork, in days (§6.20).
pub const HARD_FORK_NOTICE_DAYS: u64 = 30;

// ---------------------------------------------------------------------------------------------
// A.7 Validation
// ---------------------------------------------------------------------------------------------

/// Consensus. Cycle budget of cost class S (§8.2, §9.4).
pub const COST_CLASS_S_CYCLES: u64 = 20_000_000;
/// Consensus. Cycle budget of cost class M.
pub const COST_CLASS_M_CYCLES: u64 = 100_000_000;
/// Consensus. Cycle budget of cost class L.
pub const COST_CLASS_L_CYCLES: u64 = 500_000_000;
/// Operations. Receipt-log and audit-log roots are anchored every 100 blocks (§7.6, §8.2).
pub const ANCHOR_INTERVAL: u64 = 100;

// ---------------------------------------------------------------------------------------------
// A.8 Network and storage
// ---------------------------------------------------------------------------------------------

/// Policy. Outbound peer limit (§6.17).
pub const PEERS_OUTBOUND: usize = 50;
/// Policy. Inbound peer limit (§6.17).
pub const PEERS_INBOUND: usize = 125;
/// Policy. Bodies kept in pruned mode (§6.18).
pub const PRUNED_BODIES: u64 = 10_000;
/// Policy. State snapshot interval (§6.18).
pub const SNAPSHOT_INTERVAL: u64 = 10_000;

// ---------------------------------------------------------------------------------------------
// A.9 Tables and operator tooling
// ---------------------------------------------------------------------------------------------

/// Default. Perturbed robustness runs (§13.3).
pub const ROBUSTNESS_VARIANTS: u16 = 8;
/// Default. Variants that must persist (§13.3).
pub const PERSISTENCE_MIN: u16 = 6;
/// Default. Persistence threshold offset: S ≥ `Cal_t(b − 2 bits)` (§13.3).
pub const PERSISTENCE_RARITY_OFFSET: i64 = 2 * BIT_UNIT;
/// Policy. Nearest neighbours in the novelty score (§13.4).
pub const NOVELTY_K: usize = 15;
/// Policy. Daily candidates: top 0.01% per table, in parts per million (§13.4).
pub const DAILY_CANDIDATES_PPM: u64 = 100;
/// Consensus (ADR 0142). Blocks in one held-out window: the score record of a model closes when the last block of a window of this length
/// is executed.
pub const TRAIN_WINDOW_BLOCKS: u64 = 720;
/// Consensus (ADR 0142). The held-out seeds of block h come from the hash of block h − this many, so they are fixed long before the
/// block they score and before the model they score is known.
pub const HELDOUT_LAG_BLOCKS: u64 = 720;
/// Genesis default (ADR 0142). Training seeds per block step.
pub const TRAIN_K_DEFAULT: u16 = 32;
/// Genesis default (ADR 0142). Held-out seeds per block.
pub const TRAIN_H_DEFAULT: u16 = 8;
/// Genesis default (ADR 0142). Learning rate, Q16 (0.5).
pub const TRAIN_LR_Q16_DEFAULT: i64 = 32_768;
/// Genesis default (ADR 0142). Largest Euclidean norm of the mean gradient of one step, in Q16 gradient units (4.0).
pub const TRAIN_CLIP_DEFAULT: i64 = 262_144;
/// Genesis default (ADR 0142). The constant the held-out Brier score of a model is compared with, Q16: about one run in ten is positive
/// (ADR 0130).
pub const TRAIN_BASELINE_Q16_DEFAULT: i64 = 6_554;
/// Consensus bound (ADR 0142). Most training seeds a genesis may ask of one block step (every node simulates all of them).
pub const TRAIN_K_MAX: u16 = 256;
/// Consensus bound (ADR 0142). Most held-out seeds a genesis may ask of one block.
pub const TRAIN_H_MAX: u16 = 64;
/// Consensus bound (ADR 0142). Largest number of input features of a model.
pub const MODEL_MAX_DIM: u16 = 64;
/// Consensus bound (ADR 0142). Largest hidden layer of a model.
pub const MODEL_MAX_HIDDEN: u16 = 32;
/// Genesis value (ADR 0142). `training_start_height` meaning "training is off": no block reaches it.
pub const TRAINING_OFF: u64 = u64::MAX;
/// Framework rule (ADR 0145). Minimum direct attempts in a calibration campaign (§9.7).
pub const CALIBRATION_MIN_ATTEMPTS: u64 = 1_000_000;
/// Framework rule. Minimum golden vectors per table version (§9.8).
pub const GOLDEN_VECTORS_MIN: u32 = 1_000;
/// Framework rule. Nightly differential seeds per table and engine (§9.8).
pub const NIGHTLY_DIFFERENTIAL_SEEDS: u64 = 1_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supply_identities_hold() {
        assert_eq!(TESTNET_ALLOCATION + MINING_CAP, MAX_SUPPLY);
        assert_eq!(TESTNET_ALLOCATION, MAX_SUPPLY / 100);
        // The largest conversion payout plus its largest loyalty bonus fills the ceiling exactly.
        assert_eq!(TESTNET_CONVERSION_CAP + LOYALTY_BONUS_MAX, TESTNET_ALLOCATION);
        assert_eq!(TESTNET_CONVERSION_CAP * LOYALTY_BONUS_BPS / BPS_DENOMINATOR, LOYALTY_BONUS_MAX);
        assert_eq!(LOYALTY_WINDOW_BLOCKS, 64_800);
        assert_eq!(REWARD_MATURITY_BLOCKS, DEEP_REORG_GUARD);
        assert_eq!(FOUNDER_VESTING_BLOCKS, 365 * BLOCKS_PER_DAY);
        assert_eq!(INITIAL_SUBSIDY, 1_000_000_000);
    }

    #[test]
    fn bit_unit_values_match_appendix_a() {
        assert_eq!(L_MIN, 12 * BIT_UNIT);
        assert_eq!(L_MAX, 160 * BIT_UNIT);
        assert_eq!(CAL_STEP, BIT_UNIT / 16);
        assert_eq!(C_T_CLAMP, 0);
        assert_eq!(i64::from(ALPHA_DEFAULT_Q16), BIT_UNIT * 3 / 4);
    }

    #[test]
    fn reward_bps_sum() {
        assert_eq!(WINNER_BPS_OF_M + ROUND_POOL_BPS_OF_M, BPS_DENOMINATOR);
    }

    #[test]
    fn a_day_is_86400_seconds() {
        assert_eq!(BLOCKS_PER_DAY * TARGET_BLOCK_TIME, 86_400);
    }
}
