//! State entries (§6.3, Appendix B.6). Normative Borsh layouts.

use alloc::vec::Vec;

use borsh::{BorshDeserialize, BorshSerialize};

use crate::Address;
use crate::hash::{Hash, tagged_hash_parts};
use crate::tags;
use crate::transaction::{MultisigPolicy, RegistryAction, TableEntry};

/// An account (B.6).
#[derive(Debug, Clone, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Account {
    /// Balance in cygnets.
    pub balance: u64,
    /// Next expected nonce.
    pub nonce: u64,
    /// Optional M-of-N policy.
    pub multisig: Option<MultisigPolicy>,
    /// Optional vesting schedule (testnet-program payouts only).
    pub vesting: Option<Vesting>,
}

/// Linear vesting (B.6, §6.11 as amended by ADR 0087): 9,000 bps locked at start, unlocked over
/// 131,400 blocks.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Vesting {
    /// Allocation in cygnets.
    pub allocation: u64,
    /// Start height (genesis).
    pub start_height: u64,
    /// Locked share at start in basis points (7,500).
    pub locked_bps_at_start: u16,
    /// Unlock duration in blocks (131,400).
    pub duration_blocks: u64,
}

/// Table status: scheduled.
pub const TABLE_SCHEDULED: u8 = 0;
/// Table status: active.
pub const TABLE_ACTIVE: u8 = 1;
/// Table status: deprecated.
pub const TABLE_DEPRECATED: u8 = 2;
/// Table status: retired.
pub const TABLE_RETIRED: u8 = 3;

/// Per-table consensus state (B.6).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct TableState {
    /// Registry entry.
    pub entry: TableEntry,
    /// 0 scheduled, 1 active, 2 deprecated, 3 retired.
    pub status: u8,
    /// Per-table calibration correction `c_t`, bit units.
    pub c_t: i64,
    /// Self-correcting work term `u_t`, bit units (ADR 0118).
    pub u_t: i64,
    /// Current sponsored weight.
    pub sponsored_weight: u64,
}

/// A sponsorship campaign (B.6).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Sponsorship {
    /// Id (the `SponsorTable` tx id).
    pub id: Hash,
    /// Table.
    pub table_id: u32,
    /// Added weight.
    pub weight: u64,
    /// First block of the campaign.
    pub start_height: u64,
    /// Block after the last block of the campaign.
    pub end_height: u64,
    /// Cygnets left in `SPONSORSHIP_POOL` for this campaign.
    pub pool_remaining: u64,
}

/// ASERT anchor (B.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct DifficultyAnchor {
    /// Anchor height a.
    pub height: u64,
    /// `L_a`, bit units.
    pub l: i64,
    /// t_{a−1}, the anchor's parent timestamp.
    pub parent_timestamp: u64,
}

/// Kind byte of a Jellyfish Merkle Tree key (ADR 0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum StateKind {
    /// Account, id = 21-byte address.
    Account = 0,
    /// Table, id = `table_id` u32 LE.
    Table = 1,
    /// Sponsorship, id = 32-byte sponsorship id.
    Sponsorship = 2,
    /// Difficulty anchor, id = empty.
    DifficultyAnchor = 5,
    /// Chain totals (height, mined supply, pending round pool), id = empty.
    ChainTotals = 6,
    /// Changes scheduled for an activation height, id = height u64 LE (ADR 0013).
    Schedule = 7,
    /// Rewards of an address that have not matured yet, id = 21-byte address (ADR 0087; the
    /// kind byte of the reward lock of ADR 0047, which it replaces).
    Maturing = 8,
    // Number 9 was a removed kind (ADR 0049, removed by ADR 0143): reserved, do not reuse.
    /// Rolling vesting of the founder's Development Fund share, id = empty (ADR 0087).
    FounderVesting = 10,
    /// A testnet-program participant, id = 21-byte mainnet address (ADR 0087).
    TestnetParticipant = 11,
    /// Tokenomics genesis parameters, id = empty (ADR 0087).
    Tokenomics = 12,
    /// The AI model of a table: parameters, version and weights, id = `table_id` u32 LE (ADR 0142).
    Model = 13,
    /// The held-out score window of a table's model and its last frozen record, id = `table_id` u32 LE (ADR 0142).
    Heldout = 14,
    /// Training switches of the chain, id = empty (ADR 0142).
    TrainingParams = 15,
    /// The hash of the dataset file a real-data model trains on, id = `table_id` u32 LE (ADR 0149 part C). Written at genesis only.
    Dataset = 16,
    /// The founder's payout address: where the Development Fund credits of every block go instead of `DEV_FUND`, id = empty (ADR 0164). Written at genesis only, and only when the genesis file carries one.
    FounderPayout = 17,
}

/// The address that receives the Development Fund credits (ADR 0164).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct FounderPayoutRecord {
    /// The payout address.
    pub address: Address,
}

/// The dataset a table's real-data model trains on, bound by the genesis (ADR 0149 part C): the BLAKE3 hash, under the tag
/// `swanomaly/v1/real-data`, of the file that every node must have installed to compute a training step of that table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct DatasetRecord {
    /// `tagged_hash("swanomaly/v1/real-data", file bytes)`.
    pub hash: Hash,
}

/// Chain-wide training switch (ADR 0142). Present only when the genesis registers at least one model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct TrainingParams {
    /// First height whose block trains the model of its table; `params::TRAINING_OFF` means never.
    pub start_height: u64,
}

/// What a genesis fixes for the model of one table and no block changes (ADR 0142).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ModelParams {
    /// Training seeds simulated per block step.
    pub k: u16,
    /// Held-out seeds scored per block.
    pub h: u16,
    /// Learning rate, Q16.
    pub lr_q16: i64,
    /// Largest Euclidean norm of the mean gradient of one step (Q16 gradient units).
    pub clip: i64,
    /// The constant probability (Q16) the model's held-out Brier score is compared with.
    pub baseline_q16: i64,
}

/// The model of one AI table (ADR 0142): its parameters, how many steps it has had, its layout and its Q16 integer weights.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ModelRecord {
    /// Version of the training task the weights belong to (not the registry version of the table).
    pub task_version: u32,
    /// Steps applied since genesis: 0 at genesis, plus one per training step.
    pub version: u64,
    /// Input features.
    pub dim: u16,
    /// Hidden units; 0 is a logistic model.
    pub hidden: u16,
    /// Fixed parameters.
    pub params: ModelParams,
    /// Weights, Q16, in the layout of `swanomaly-mined-train::intnet`.
    pub weights: Vec<i32>,
}

/// A closed held-out window (ADR 0142): numerators of the Brier score of the model and of the constant baseline, over `n` held-out runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct FrozenScore {
    /// Window number: blocks `720 w ..= 720 w + 719`.
    pub window: u64,
    /// Model version when the window opened its first scored block.
    pub first_version: u64,
    /// Model version when the window closed.
    pub model_version: u64,
    /// Sum of squared errors of the model (Q32, exact).
    pub score_num: u128,
    /// Sum of squared errors of the constant baseline (Q32, exact).
    pub baseline_num: u128,
    /// Held-out runs scored.
    pub n: u64,
}

/// The open held-out window of a table and the last one closed (ADR 0142).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct HeldoutRecord {
    /// Window being filled.
    pub window: u64,
    /// Model version at the first scored block of this window (meaningful when `n > 0`).
    pub first_version: u64,
    /// Sum of squared errors of the model so far.
    pub score_num: u128,
    /// Sum of squared errors of the baseline so far.
    pub baseline_num: u128,
    /// Held-out runs scored so far.
    pub n: u64,
    /// The last window that closed with at least one scored run.
    pub frozen: Option<FrozenScore>,
}

/// One reward credit waiting for maturity: `amount` becomes spendable at
/// `height + REWARD_MATURITY_BLOCKS` (ADR 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct MaturingCredit {
    /// Height of the block that credited it.
    pub height: u64,
    /// Cygnets credited at that height.
    pub amount: u64,
}

/// Block rewards and share payouts of an address that have not matured yet (ADR 0087). At most
/// `REWARD_MATURITY_BLOCKS` credits: matured credits are dropped at the next credit.
#[derive(Debug, Clone, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Maturing {
    /// Credits by height, oldest first, one per height.
    pub credits: Vec<MaturingCredit>,
}

/// Rolling vesting of the founder's share (brief C.2, C.5, ADR 0087), in closed form. Each block
/// h' adds v(h') to `DEV_FUND_VESTING`, which unlocks linearly over the next D blocks. With the
/// window W(h) = {h' : h − D < h' ≤ h}:
/// `window_amount` = Σ v(h') and `weight` = Σ v(h') × (h' + D − h) over W(h), so
/// locked(h) = floor(weight / D). Advancing one block subtracts `window_amount` from `weight`,
/// drops v(h + 1 − D) (recomputed from the emission schedule) and adds v(h + 1) with weight D.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct FounderVesting {
    /// Σ v(h') over the window.
    pub window_amount: u64,
    /// Σ v(h') × (h' + D − h) over the window, at the height of the last executed block.
    pub weight: u128,
    /// Cygnets spent from `DEV_FUND_VESTING` by `SponsorTable` transactions; they come out of the
    /// locked coins first.
    pub sponsored: u64,
}

/// A testnet-program participant (brief F, ADR 0087).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct TestnetParticipant {
    /// Conversion payout minted at genesis.
    pub payout: u64,
    /// Bit i set when the address earned a block reward or share payout in loyalty period i
    /// (blocks 7,200 × i + 1 ..= 7,200 × (i + 1)).
    pub periods: u16,
    /// Loyalty bonus minted at block `LOYALTY_WINDOW_BLOCKS` (zero when not earned); it vests
    /// linearly over `LOYALTY_PAYOUT_BLOCKS`.
    pub bonus: u64,
}

/// Tokenomics parameters the founder sets before genesis (brief A.6, C.4, F.1, F.3; ADR 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct TokenomicsParams {
    /// Slow-start length in blocks (zero: no ramp).
    pub slow_start_blocks: u64,
    /// Subsidy at the start of the ramp, in basis points of the full subsidy.
    pub slow_start_initial_bps: u16,
    /// Share of the permanent Development Fund credit paid to the operations account, in basis
    /// points.
    pub founder_operations_bps: u16,
    /// Vesting length of the rest, in blocks.
    pub founder_vesting_blocks: u64,
    /// Testnet program ceiling (payouts plus loyalty bonuses), at most `TESTNET_ALLOCATION`.
    pub testnet_ceiling: u64,
    /// Conversion pool of testnet mining.
    pub testnet_conversion_cap: u64,
    /// tSWNM per SWNM (used by the off-chain ledger; recorded for audit).
    pub testnet_tswnm_per_swnm: u64,
    /// Permanent Development Fund share of the subsidy, in basis points.
    pub dev_fund_bps: u16,
    /// Development Fund share of the subsidy during the launch fund, in basis points.
    pub launch_dev_fund_bps: u16,
    /// The launch fund covers blocks 1..=`launch_fund_blocks` (zero: none).
    pub launch_fund_blocks: u64,
}

impl TokenomicsParams {
    /// The brief's values (tokenomics brief of 2026-11-26), with the slow start switched off on
    /// the local devnet so development runs pay the full subsidy from block 1 (ADR 0047, kept).
    #[must_use]
    pub const fn brief_defaults(network: crate::Network) -> TokenomicsParams {
        use crate::params::{
            DEV_FUND_BPS, FOUNDER_OPERATIONS_BPS, FOUNDER_VESTING_BLOCKS, LAUNCH_DEV_FUND_BPS, LAUNCH_FUND_BLOCKS,
            SLOW_START_BLOCKS, SLOW_START_INITIAL_BPS, TESTNET_ALLOCATION, TESTNET_CONVERSION_CAP,
            TESTNET_TSWNM_PER_SWNM,
        };
        TokenomicsParams {
            slow_start_blocks: if matches!(network, crate::Network::Devnet) { 0 } else { SLOW_START_BLOCKS },
            slow_start_initial_bps: SLOW_START_INITIAL_BPS,
            founder_operations_bps: FOUNDER_OPERATIONS_BPS,
            founder_vesting_blocks: FOUNDER_VESTING_BLOCKS,
            testnet_ceiling: TESTNET_ALLOCATION,
            testnet_conversion_cap: TESTNET_CONVERSION_CAP,
            testnet_tswnm_per_swnm: TESTNET_TSWNM_PER_SWNM,
            dev_fund_bps: DEV_FUND_BPS,
            launch_dev_fund_bps: LAUNCH_DEV_FUND_BPS,
            launch_fund_blocks: LAUNCH_FUND_BLOCKS,
        }
    }
}

// Supply view (not a state entry): the data behind the explorer labels and the supply
// dashboard, read from state by swanomaly_state::tokenomics::snapshot (ADR 0087).

/// One labelled protocol account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelledAccount {
    /// Address.
    pub address: Address,
    /// Balance.
    pub balance: u64,
    /// Spendable in the next block by an ordinary transaction.
    pub spendable: u64,
}

/// Supply figures at the tip (all amounts in cygnets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenomicsSnapshot {
    /// Genesis parameters.
    pub params: TokenomicsParams,
    /// Height of the last executed block.
    pub height: u64,
    /// Coins created by mining so far.
    pub mined_supply: u64,
    /// Ceiling of mining: `MINING_CAP` minus the coins the slow start does not emit.
    pub mining_ceiling: u64,
    /// Coins the slow start does not emit, never created.
    pub slow_start_unemitted: u64,
    /// Subsidy of the next block as a share of the full era subsidy, in basis points (10,000 after
    /// the slow start).
    pub slow_start_factor_bps: u64,
    /// Public operations account (`DEV_FUND`, label "Founder operations account").
    pub operations: LabelledAccount,
    /// Founder vesting account (`DEV_FUND_VESTING`, label "Founder vesting account").
    pub founder_vesting: LabelledAccount,
    /// Founder coins still vesting.
    pub founder_vesting_locked: u64,
    /// Cygnets the vesting account spent in `SponsorTable` transactions.
    pub founder_sponsored: u64,
    /// Locked coins not yet consumed by sponsorships (reserved for `SponsorTable`).
    pub founder_reserved: u64,
    /// Burned coins (fees, sponsorships).
    pub burned: u64,
    /// Testnet-program participants.
    pub testnet_participants: u64,
    /// Testnet payouts minted at genesis.
    pub testnet_payouts: u64,
    /// Testnet payouts still vesting at the next block.
    pub testnet_vesting_locked: u64,
    /// Loyalty bonuses minted at block 64,800 (zero before).
    pub loyalty_bonuses: u64,
    /// Loyalty bonuses still vesting at the next block.
    pub loyalty_locked: u64,
    /// Sum of every account balance, the burn account included (immature rewards are part of a
    /// balance).
    pub account_balances: u64,
    /// Share pool of the last block, credited by the next one.
    pub round_pool: u64,
    /// Sponsorship pool balance.
    pub sponsorship_pool: u64,
}

impl TokenomicsSnapshot {
    /// Every coin ever created: account balances plus the pending round pool.
    #[must_use]
    pub const fn created(&self) -> u64 {
        self.account_balances.saturating_add(self.round_pool)
    }

    /// Created minus burned.
    #[must_use]
    pub const fn total_supply(&self) -> u64 {
        self.created().saturating_sub(self.burned)
    }

    /// Total supply minus what is locked or held by a protocol pool (ADR 0106): founder, testnet
    /// and loyalty amounts still vesting, the sponsorship pool
    /// and the pending round pool. The founder operations account is liquid and counts.
    #[must_use]
    pub const fn circulating_supply(&self) -> u64 {
        self.total_supply()
            .saturating_sub(self.founder_vesting_locked)
            .saturating_sub(self.testnet_vesting_locked)
            .saturating_sub(self.loyalty_locked)
            .saturating_sub(self.sponsorship_pool)
            .saturating_sub(self.round_pool)
    }
}

/// JMT key = H("swanomaly/v1/state-key", kind byte ‖ id bytes) (B.6).
#[must_use]
pub fn state_key(kind: StateKind, id: &[u8]) -> Hash {
    tagged_hash_parts(tags::STATE_KEY, &[&[kind as u8], id])
}

/// Chain-wide totals kept in state (ADR 0006 row 7, ADR 0013).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ChainTotals {
    /// Height of the last executed block.
    pub height: u64,
    /// Cygnets created by mining so far, mined(h) of §6.11.
    pub mined_supply: u64,
    /// Round share pool of the last block, paid in the next block (§6.12).
    pub round_pool: u64,
}

/// A change that takes effect at an activation height A (ADR 0013). It is applied at the end of
/// block A − 1, so the registry snapshot used by the draw of block A already contains it (§6.5).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum ScheduledChange {
    /// A delayed registry action (`Add`, `Upgrade`, `Reweight`, non-emergency `Deprecate`).
    Registry(RegistryAction),
    /// End of a sponsorship campaign: its weight leaves the table.
    SponsorshipEnd {
        /// Sponsorship id.
        id: Hash,
    },
}
