//! Block state transition and validity checks (§6.5–§6.12, §6.10 order, ADR 0013).
//!
//! Inside one block the order is fixed: transactions in body order, then the payout of the
//! previous round's share pool, then this block's subsidy and fee allocation, then the per-table
//! correction `c_t` of the drawn table, then the changes scheduled for the next height (so the
//! registry snapshot that draws block h + 1 already contains them, §6.5), then the training step of the drawn table (ADR 0142) and of every
//! training-only model table (ADR 0172). Rewards are credited after the transactions, so they cannot be spent in the block that creates them.

use borsh::BorshDeserialize;
use swanomaly_consensus::difficulty::{
    asert_l_with, correct_c_t, correct_u_t, recentre_u, split, stall_relief_time, table_l,
};
use swanomaly_consensus::draw::{beacon_input, draw};
use swanomaly_consensus::emission::{
    Allocation, Ramp, advance_founder_vesting, allocate, founder_reserved, founder_shares, founder_vesting_credit,
    loyalty_bonus, round_payout, subsidy_with,
};
use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block, ticket_wins_share};
use swanomaly_consensus::rules::{check_share_list, check_timestamp};
use swanomaly_primitives::address::protocol_accounts::{BURN, DEV_FUND_VESTING};
use swanomaly_primitives::block::{Block, BlockHeader, KNOWN_FLAGS, ShareLeaf, Template, share_root, tx_root};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::params::{BPS_DENOMINATOR, SHARE_PRODUCER_BPS};
use swanomaly_primitives::params::{FOUNDER_RELEASE_KEEP, LOYALTY_BONUS_MAX, LOYALTY_WINDOW_BLOCKS};
use swanomaly_primitives::params::{L_MAX, L_MIN, MAX_BLOCK_SIZE, PROTOCOL_VERSION};
use swanomaly_primitives::state::HeldoutRecord;
use swanomaly_primitives::state::{
    ChainTotals, ScheduledChange, StateKind, TABLE_ACTIVE, TableState, TestnetParticipant,
};
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, ZERO_HASH};

use crate::error::{BlockError, TxError};
use crate::exec::{self, TxContext, protocol};
use crate::replay::AttemptReplay;
use crate::store::{ChangeSet, Overlay, StateKey, Store};
use crate::train::{
    ModelTrainer, TrainError, TrainRequest, accumulate, close_window, closes_window, heldout_seed, train_seed,
    window_of,
};

/// Chain data the state does not hold, supplied by the node for block h.
#[derive(Debug, Clone, Copy)]
pub struct ChainView<'a> {
    /// Chain id of the network.
    pub chain_id: u32,
    /// Genesis block hash (beacon padding, §6.5).
    pub genesis_hash: Hash,
    /// Header of block h − 1.
    pub parent: &'a BlockHeader,
    /// Hash of block h − 1.
    pub parent_hash: Hash,
    /// Hashes of blocks h − 1, h − 2, … (up to 6; fewer near genesis).
    pub ancestors: &'a [Hash],
    /// Timestamps of blocks h − 1, h − 2, … (up to 11; fewer near genesis).
    pub timestamps: &'a [u64],
    /// Hash of the block at height h − 720 on this chain, the anchor of the held-out seeds (ADR 0142); `None` when h < 720.
    pub heldout_anchor: Option<Hash>,
    /// First height at which the stall relief applies (ADR 0151); `u64::MAX` when it is not active.
    pub stall_relief_from: u64,
    /// Factor applied to the waiting time the stall relief counts (ADR 0165): `Network::stall_relief_scale`.
    pub stall_relief_scale: u64,
    /// First height of the open lottery (`Network::open_lottery_from`); `u64::MAX` when it is not active.
    pub open_lottery_from: u64,
    /// ASERT half-life of the network, in seconds (ADR 0153): `Network::asert_half_life`.
    pub asert_half_life: i64,
    /// First height at which the unlocked coins of `DEV_FUND_VESTING` move to `DEV_FUND` (ADR 0158); `u64::MAX` when it is not active.
    pub founder_release_from: u64,
}

impl ChainView<'_> {
    /// Height of the block being built or checked.
    #[must_use]
    pub fn height(&self) -> u64 {
        self.parent.height + 1
    }
}

/// Header fields every node computes for block h (§6.10 step 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected {
    /// Drawn table.
    pub table_id: u32,
    /// Its registry version.
    pub table_version: u32,
    /// L.
    pub difficulty_bits: i64,
    /// b.
    pub rarity_bits: i64,
    /// `α_t` × L − `c_t` exceeded `cal_max` (§6.8 step 2): nodes raise an alert.
    pub calibration_extension_alert: bool,
}

/// Computes table, version, L and b for block h with the parent's timestamp, which is the difficulty of a round that ends
/// inside the stall grace (§6.5, §6.8). Consensus checks and templates use [`expected_fields_at`] with the block's timestamp.
pub fn expected_fields(store: &Store, chain: &ChainView<'_>) -> Result<Expected, BlockError> {
    expected_fields_at(store, chain, chain.parent.timestamp)
}

/// Computes table, version, L and b for block h whose timestamp is `timestamp` (§6.5, §6.8, ADR 0151): the draw does not
/// depend on the timestamp, the global ASERT does once the block is late by more than the stall grace.
pub fn expected_fields_at(store: &Store, chain: &ChainView<'_>, timestamp: u64) -> Result<Expected, BlockError> {
    expected_fields_over(&Overlay::new(store), chain, timestamp)
}

/// As [`expected_fields_at`], over any view of the state of block h − 1: the node reads the state of a fork point from the tip state and
/// the undo records of the blocks above it, to check a side block before it stores it or switches to its branch.
pub fn expected_fields_over(view: &Overlay<'_>, chain: &ChainView<'_>, timestamp: u64) -> Result<Expected, BlockError> {
    let h = chain.height();
    let ancestors = beacon_input(chain.ancestors, &chain.genesis_hash);
    let table_id = draw(&ancestors, &view.draw_candidates()?).map_err(|_| BlockError::Header("table_id"))?;
    let table = view.table(table_id)?.ok_or(BlockError::Header("table_id"))?;
    // Global ASERT, then the work of this table: static offset and self-correcting term (ADR 0118).
    let asert_time =
        stall_relief_time(chain.parent.timestamp, timestamp, h, chain.stall_relief_from, chain.stall_relief_scale);
    let l_global = asert_l_with(&view.difficulty_anchor()?, h, asert_time, chain.asert_half_life);
    let l = table_l(l_global, table.entry.work_offset, table.u_t);
    let s = split(l, table.entry.alpha_q16, table.c_t, table.entry.cal_min, table.entry.cal_max);
    Ok(Expected {
        table_id,
        table_version: table.entry.version,
        difficulty_bits: l,
        rarity_bits: if h >= chain.open_lottery_from { 0 } else { s.rarity_bits },
        calibration_extension_alert: h < chain.open_lottery_from && s.calibration_extension_alert,
    })
}

/// Result of executing a block body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Executed {
    /// State writes.
    pub changes: ChangeSet,
    /// Root after the block.
    pub state_root: Hash,
    /// Root of the included transactions.
    pub tx_root: Hash,
    /// Root of the paid shares.
    pub share_root: Hash,
    /// Transactions executed, in order.
    pub transactions: Vec<SignedTransaction>,
    /// Transactions skipped while assembling a template, with the reason.
    pub rejected: Vec<(usize, TxError)>,
    /// Sum of fees.
    pub fees: u64,
    /// Subsidy and fee allocation of this block.
    pub allocation: Allocation,
}

struct Run<'a> {
    miner: Address,
    timestamp: u64,
    table_id: u32,
    /// The round of this block: what every share it lists must carry.
    round: RoundParams,
    transactions: &'a [SignedTransaction],
    payouts: &'a [ShareLeaf],
    /// `Some(byte budget)` when assembling a template: invalid or oversize transactions are
    /// skipped instead of failing the block.
    assemble: Option<usize>,
}

/// The parameters every share of one round must carry: the round of the block at `height` competing on `prev_hash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundParams {
    /// Height of the block the round competes for.
    pub height: u64,
    /// Hash of the parent those blocks build on.
    pub prev_hash: Hash,
    /// Drawn table.
    pub table_id: u32,
    /// Its version.
    pub table_version: u32,
    /// L at that height.
    pub difficulty_bits: i64,
    /// b at that height.
    pub rarity_bits: i64,
}

impl RoundParams {
    /// The round a block closed: its own height, parent and drawn fields.
    #[must_use]
    pub fn of_block(header: &BlockHeader) -> RoundParams {
        RoundParams {
            height: header.height,
            prev_hash: header.prev_hash,
            table_id: header.table_id,
            table_version: header.table_version,
            difficulty_bits: header.difficulty_bits,
            rarity_bits: header.rarity_bits,
        }
    }

    /// The open round on top of `tip_hash` at `height`, with the fields the next block must carry.
    #[must_use]
    pub fn open(height: u64, tip_hash: Hash, expected: &Expected) -> RoundParams {
        RoundParams {
            height,
            prev_hash: tip_hash,
            table_id: expected.table_id,
            table_version: expected.table_version,
            difficulty_bits: expected.difficulty_bits,
            rarity_bits: expected.rarity_bits,
        }
    }
}

/// Checks one share against its round: same parent, height, table and difficulty as the block it competed for, the nonce replays
/// to the trace digest it names, and both the score and the ticket reach the share threshold (§6.10 step 6, ADR 0139).
pub fn check_share(
    chain_id: u32,
    round: &RoundParams,
    leaf: &ShareLeaf,
    replay: &dyn AttemptReplay,
) -> Result<(), BlockError> {
    let t = &leaf.template;
    if t.version != PROTOCOL_VERSION
        || t.chain_id != chain_id
        || t.height != round.height
        || t.prev_hash != round.prev_hash
        || t.table_id != round.table_id
        || t.table_version != round.table_version
        || t.difficulty_bits != round.difficulty_bits
        || t.rarity_bits != round.rarity_bits
        || t.flags != 0
    {
        return Err(BlockError::Shares("share template is not of this round"));
    }
    let template_hash = t.hash()?;
    // The public ticket is a hash of the claimed trace digest: it is checked before the simulator runs. A share is accepted only if
    // every condition holds, so the order changes which message a bad share gets, never whether it is accepted.
    if leaf.ticket != ticket(&leaf.trace_digest, &template_hash)
        || !ticket_wins_share(&leaf.ticket, t.difficulty_bits, t.rarity_bits)
    {
        return Err(BlockError::Shares("share ticket"));
    }
    let seed = attempt_seed(&template_hash, &leaf.nonce);
    let replayed = replay
        .replay(t.table_id, t.table_version, &seed, t.rarity_bits)
        .map_err(|_| BlockError::Shares("share replay"))?;
    if replayed.trace_digest != leaf.trace_digest || !replayed.wins_share {
        return Err(BlockError::Shares("share does not replay to its trace or misses the rarity threshold"));
    }
    Ok(())
}

/// Checks the shares a block lists by replaying every one: they belong to the round of the block itself (ADR 0177), so they were computed
/// on its parent, and none of an earlier round can be paid. Returns their number, or `None` when the block lists none.
fn check_shares(
    chain: &ChainView<'_>,
    round: &RoundParams,
    payouts: &[ShareLeaf],
    replay: &dyn AttemptReplay,
) -> Result<Option<u16>, BlockError> {
    if payouts.is_empty() {
        return Ok(None);
    }
    check_share_list(payouts).map_err(|_| BlockError::Shares("payout list not sorted, unique and capped"))?;
    for leaf in payouts {
        check_share(chain.chain_id, round, leaf, replay)?;
    }
    u16::try_from(payouts.len()).map(Some).map_err(|_| BlockError::Shares("too many shares"))
}

/// Mints the loyalty bonus of every participant whose linked address earned in at least 6 of the
/// 9 periods (brief F.5, ADR 0087). A bonus not earned is never minted. The genesis check keeps
/// the payouts within 160,000 SWNM, so the bonuses stay within 40,000 SWNM; a larger total means
/// corrupt state.
pub(crate) fn settle_loyalty(view: &mut Overlay<'_>) -> Result<(), crate::StateError> {
    let mut total: u64 = 0;
    for (key, bytes) in view.entries_of_kind(StateKind::TestnetParticipant) {
        let mut p = TestnetParticipant::try_from_slice(&bytes).map_err(|_| crate::StateError::Corrupt)?;
        let bonus = loyalty_bonus(&p);
        if bonus == 0 {
            continue;
        }
        total = total.checked_add(bonus).ok_or(crate::StateError::Corrupt)?;
        let address = Address(key.id.as_slice().try_into().map_err(|_| crate::StateError::Corrupt)?);
        p.bonus = bonus;
        view.put(key, &p)?;
        view.credit(&address, bonus)?;
    }
    if total > LOYALTY_BONUS_MAX {
        return Err(crate::StateError::Corrupt);
    }
    Ok(())
}

/// Whether `table` is a training-only model table (ADR 0172): a base weight of 0 (ADR 0127: never drawn) and a model in state. Such a
/// table is trained on every block and takes no part in the work terms of the drawn tables.
fn is_training_only_model(view: &Overlay<'_>, table: &TableState) -> Result<bool, crate::StateError> {
    Ok(table.entry.base_weight == 0 && view.model(table.entry.table_id)?.is_some())
}

/// Re-centres the self-correcting work terms of the Active tables, in `table_id` order (ADR 0118). A training-only model table is left
/// out (ADR 0172): it is never mined, so it must not move the work terms of the tables that are.
fn recentre_work_terms(view: &mut Overlay<'_>) -> Result<(), crate::StateError> {
    let mut active: Vec<TableState> = Vec::new();
    for t in view.tables()? {
        if t.status == TABLE_ACTIVE && !is_training_only_model(view, &t)? {
            active.push(t);
        }
    }
    let mut terms: Vec<i64> = active.iter().map(|t| t.u_t).collect();
    recentre_u(&mut terms);
    for (t, u) in active.iter_mut().zip(terms) {
        if t.u_t != u {
            t.u_t = u;
            view.set_table(t)?;
        }
    }
    Ok(())
}

/// The training steps of block h, then the close of the held-out windows (ADR 0142, an internal working paper; ADR 0172).
///
/// Nothing happens (and nothing is written) when the genesis registered no model or when h is below `training_start_height`. Otherwise
/// the drawn table is stepped (nothing to do when it has no model), then, in `table_id` order, every Active training-only model table,
/// whatever the draw. The block whose height ends a window of 720 then freezes the window of every model.
fn train_block(
    view: &mut Overlay<'_>,
    chain: &ChainView<'_>,
    drawn: u32,
    trainer: &dyn ModelTrainer,
) -> Result<(), BlockError> {
    let h = chain.height();
    let Some(switches) = view.training_params()? else { return Ok(()) };
    if h < switches.start_height {
        return Ok(());
    }
    step_model(view, chain, drawn, trainer)?;
    let mut ids = view.model_tables()?;
    ids.sort_unstable();
    for id in ids {
        if id == drawn {
            continue;
        }
        let Some(table) = view.table(id)? else { continue };
        if table.status == TABLE_ACTIVE && table.entry.base_weight == 0 {
            step_model(view, chain, id, trainer)?;
        }
    }
    if closes_window(h) {
        for id in view.model_tables()? {
            let (Some(model), Some(record)) = (view.model(id)?, view.heldout(id)?) else { continue };
            view.put(StateKey::heldout(id), &close_window(&record, &model))?;
        }
    }
    Ok(())
}

/// The training step of one table at block h. Nothing happens when the table has no model. Otherwise the K training seeds are fixed by
/// the parent block, the H held-out seeds by the block 720 earlier; the trainer returns the new weights and the held-out sums of the
/// model as it was before the step. The model version goes up by one and the sums join the open window of the table.
fn step_model(
    view: &mut Overlay<'_>,
    chain: &ChainView<'_>,
    table_id: u32,
    trainer: &dyn ModelTrainer,
) -> Result<(), BlockError> {
    let h = chain.height();
    let Some(mut model) = view.model(table_id)? else { return Ok(()) };
    let train_seeds: Vec<Hash> =
        (0..u32::from(model.params.k)).map(|i| train_seed(&chain.parent_hash, h, table_id, i)).collect();
    let heldout_seeds: Vec<Hash> = match chain.heldout_anchor {
        Some(anchor) => (0..u32::from(model.params.h)).map(|j| heldout_seed(&anchor, h, table_id, j)).collect(),
        None => Vec::new(),
    };
    let outcome = trainer
        .train(&TrainRequest {
            table_id,
            task_version: model.task_version,
            dim: model.dim,
            hidden: model.hidden,
            weights: &model.weights,
            params: &model.params,
            train_seeds: &train_seeds,
            heldout_seeds: &heldout_seeds,
            data_hash: view.dataset(table_id)?.map(|d| d.hash),
        })
        .map_err(|e| match e {
            TrainError::NoTask => BlockError::Train("no training task for the table"),
            TrainError::Failed => BlockError::Train("the training step failed"),
            TrainError::WrongData => BlockError::Train("the dataset is not the one the genesis binds"),
        })?;
    if outcome.weights.len() != model.weights.len() {
        return Err(BlockError::Train("malformed result"));
    }
    if usize::try_from(outcome.heldout.n).map_or(true, |n| n > heldout_seeds.len()) {
        return Err(BlockError::Train("more held-out runs scored than asked"));
    }
    let record = view.heldout(table_id)?.unwrap_or(HeldoutRecord { window: window_of(h), ..HeldoutRecord::default() });
    let record = accumulate(&record, &outcome.heldout, model.version).ok_or(crate::StateError::Corrupt)?;
    model.weights = outcome.weights;
    model.version = model.version.checked_add(1).ok_or(crate::StateError::Corrupt)?;
    view.put(StateKey::model(table_id), &model)?;
    view.put(StateKey::heldout(table_id), &record)?;
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "one block, in the order of the specification: attempts, rewards, vesting return, model training"
)]
fn run(
    store: &Store,
    chain: &ChainView<'_>,
    r: &Run<'_>,
    replay: &dyn AttemptReplay,
    trainer: &dyn ModelTrainer,
) -> Result<Executed, BlockError> {
    let h = chain.height();
    let mut view = Overlay::new(store);
    let ctx = TxContext { chain_id: chain.chain_id, height: h };

    // Step 5: transactions.
    let mut fees: u64 = 0;
    let mut included = Vec::new();
    let mut rejected = Vec::new();
    let mut used = 0usize;
    for (index, stx) in r.transactions.iter().enumerate() {
        if let Some(budget) = r.assemble {
            let len = exec::encoded_len(stx).map_err(|error| BlockError::Transaction { index, error })?;
            if used + len > budget {
                continue;
            }
            let cp = view.checkpoint();
            match exec::apply(&mut view, &ctx, stx) {
                Ok(fee) => {
                    fees = fees.checked_add(fee).ok_or(BlockError::Transaction { index, error: TxError::Overflow })?;
                    used += len;
                    included.push(stx.clone());
                }
                Err(error) => {
                    view.rollback(cp);
                    rejected.push((index, error));
                }
            }
        } else {
            let fee = exec::apply(&mut view, &ctx, stx).map_err(|error| BlockError::Transaction { index, error })?;
            fees = fees.checked_add(fee).ok_or(BlockError::Transaction { index, error: TxError::Overflow })?;
            included.push(stx.clone());
        }
    }

    // Step 6: the shares this block lists, paid from the pool at hand (ADR 0177). Each is worth the same whatever the list holds; the
    // builder of the block takes `SHARE_PRODUCER_BPS` of it, the miner of the share the rest.
    let totals = view.chain_totals()?;
    let paid = check_shares(chain, &r.round, r.payouts, replay)?;
    let payout = round_payout(totals.round_pool, paid);
    let listing_fee =
        u64::try_from(u128::from(payout.per_share) * u128::from(SHARE_PRODUCER_BPS) / u128::from(BPS_DENOMINATOR))
            .map_err(|_| crate::StateError::Corrupt)?;
    // Every share payout matures after 720 blocks (ADR 0087).
    for leaf in r.payouts {
        view.credit_reward(&leaf.miner(), payout.per_share - listing_fee, h)?;
    }
    if let Some(n) = paid {
        view.credit_reward(&r.miner, listing_fee * u64::from(n), h)?;
    }

    // Step 7: this block's allocation (§6.12) with the genesis parameters (ADR 0087).
    let params = view.tokenomics()?;
    let b = subsidy_with(Ramp::of(&params), h, totals.mined_supply);
    let allocation = allocate(&params, h, b, fees);
    // The founder's share: of the permanent 5%, 60% to the operations account with the normal
    // maturity and 40% vesting over 262,800 blocks from this block, tracked in closed form
    // (brief C, ADR 0087); the launch fund's extra share goes to operations (ADR 0099).
    let (operations, vesting) = founder_shares(&params, &allocation);
    // ADR 0164: the fund account is the founder's payout address when the genesis has one, else `DEV_FUND`.
    let fund = view.fund_account()?;
    view.credit_maturing(&fund, operations, h)?;
    view.credit(&protocol(DEV_FUND_VESTING), vesting)?;
    if founder_vesting_credit(&params, h) != vesting {
        return Err(crate::StateError::Corrupt.into());
    }
    let fv = advance_founder_vesting(&view.founder_vesting()?, &params, h).ok_or(crate::StateError::Corrupt)?;
    view.put(StateKey::founder_vesting(), &fv)?;
    // ADR 0158: what is not reserved on the vesting account (the coins that have unlocked) moves to the fund account, every block.
    if h >= chain.founder_release_from {
        let vesting_account = protocol(DEV_FUND_VESTING);
        let release = view
            .account(&vesting_account)?
            .balance
            .saturating_sub(founder_reserved(&fv, &params))
            .saturating_sub(FOUNDER_RELEASE_KEEP);
        if release > 0 {
            view.debit(&vesting_account, release)?;
            view.credit(&fund, release)?;
        }
    }
    // Rounding remainders of the split go to the operations account (ADR 0140). The unpaid part of the previous round pool (a round
    // with no paid share, or the remainder of the division) is carried into this block's pool: it stays with the miners.
    view.credit(&fund, allocation.dust)?;
    // The winner's reward matures after 720 blocks; there is no other miner lock (brief B).
    view.credit_reward(&r.miner, allocation.winner, h)?;
    view.credit(&protocol(BURN), allocation.fee_burn)?;
    view.set_chain_totals(&ChainTotals {
        height: h,
        mined_supply: totals.mined_supply.checked_add(b).ok_or(crate::StateError::Corrupt)?,
        round_pool: allocation.round_pool.checked_add(payout.carry).ok_or(crate::StateError::Corrupt)?,
    })?;

    // Testnet loyalty bonuses, computed once at the end of block 64,800 (brief F.5).
    if h == LOYALTY_WINDOW_BLOCKS {
        settle_loyalty(&mut view)?;
    }

    // Sponsorship releases of the drawn table into this block's round pool (§6.15, ADR 0017).
    exec::release_sponsorships(&mut view, r.table_id, h).map_err(|e| match e {
        TxError::State(s) => BlockError::State(s),
        _ => BlockError::State(crate::StateError::Corrupt),
    })?;

    // Per-table correction of the drawn table (§6.8 step 4).
    let mut table = view.table(r.table_id)?.ok_or(BlockError::Header("table_id"))?;
    table.c_t = correct_c_t(table.c_t, r.timestamp, chain.parent.timestamp);
    // Self-correcting work term of the drawn table, then the terms of all Active tables are re-centred (ADR 0118).
    table.u_t = correct_u_t(table.u_t, r.timestamp, chain.parent.timestamp);
    view.set_table(&table)?;
    recentre_work_terms(&mut view)?;

    // Changes activating at h + 1.
    for change in view.schedule(h + 1)? {
        let applied = match change {
            ScheduledChange::Registry(action) => exec::apply_scheduled_registry(&mut view, &action),
            ScheduledChange::SponsorshipEnd { id } => exec::end_sponsorship(&mut view, &id),
        };
        applied.map_err(|e| match e {
            TxError::State(s) => BlockError::State(s),
            _ => BlockError::State(crate::StateError::Corrupt),
        })?;
    }
    view.delete(StateKey::schedule(h + 1));

    // Training steps (the drawn table, then the training-only model tables), then the close of the held-out windows (ADR 0142, 0172).
    train_block(&mut view, chain, r.table_id, trainer)?;

    let changes = view.into_changes();
    let state_root = store.preview_root(&changes)?;
    Ok(Executed {
        changes,
        state_root,
        tx_root: tx_root(&included)?,
        share_root: share_root(r.payouts)?,
        transactions: included,
        rejected,
        fees,
        allocation,
    })
}

/// Inputs for a block template (`get_template`, §6.19, §12.3).
#[derive(Debug, Clone)]
pub struct TemplateRequest {
    /// Miner payout address.
    pub miner: Address,
    /// Header timestamp.
    pub timestamp: u64,
    /// Candidate transactions in priority order (from the mempool).
    pub candidates: Vec<SignedTransaction>,
    /// Paid shares of round h − 1, sorted (`select_paid_shares`).
    pub share_payouts: Vec<ShareLeaf>,
}

/// A template ready for mining, with the body parts it commits to.
#[derive(Debug, Clone)]
pub struct Assembled {
    /// The template T of §6.6.
    pub template: Template,
    /// Execution result (transactions, roots, state writes).
    pub executed: Executed,
    /// Header fields computed by consensus.
    pub expected: Expected,
}

/// Bytes a block spends outside its transactions, plus a margin for the length prefixes.
fn fixed_overhead(req: &TemplateRequest) -> Result<usize, BlockError> {
    let shares = encode(&req.share_payouts)?.len();
    // Header (265) + margin for the length prefixes.
    Ok(shares + 265 + 1_024)
}

/// Builds a template: computes the consensus fields, executes candidate transactions in order
/// (skipping invalid ones and those that do not fit in 2 MB) and fills every root.
pub fn assemble(
    store: &Store,
    chain: &ChainView<'_>,
    req: &TemplateRequest,
    replay: &dyn AttemptReplay,
    trainer: &dyn ModelTrainer,
) -> Result<Assembled, BlockError> {
    let expected = expected_fields_at(store, chain, req.timestamp)?;
    let budget = MAX_BLOCK_SIZE.saturating_sub(fixed_overhead(req)?);
    let executed = run(
        store,
        chain,
        &Run {
            miner: req.miner,
            timestamp: req.timestamp,
            table_id: expected.table_id,
            round: RoundParams::open(chain.height(), chain.parent_hash, &expected),
            transactions: &req.candidates,
            payouts: &req.share_payouts,
            assemble: Some(budget),
        },
        replay,
        trainer,
    )?;
    let template = Template {
        version: PROTOCOL_VERSION,
        chain_id: chain.chain_id,
        height: chain.height(),
        prev_hash: chain.parent_hash,
        timestamp: req.timestamp,
        table_id: expected.table_id,
        table_version: expected.table_version,
        difficulty_bits: expected.difficulty_bits,
        rarity_bits: expected.rarity_bits,
        flags: 0,
        tx_root: executed.tx_root,
        share_root: executed.share_root,
        state_root: executed.state_root,
        miner: req.miner,
    };
    Ok(Assembled { template, executed, expected })
}

/// Checks a block against the state at its parent, in the order of §6.10, and returns the state
/// writes to commit. `node_clock` is the node's wall clock, used only by the 900 s future rule. `replay` runs the table
/// engines: the winning attempt and every paid share are replayed here, so no certificate is needed (ADR 0139).
pub fn validate_block(
    store: &Store,
    chain: &ChainView<'_>,
    block: &Block,
    node_clock: u64,
    replay: &dyn AttemptReplay,
    trainer: &dyn ModelTrainer,
) -> Result<Executed, BlockError> {
    let header = &block.header;
    let body = &block.body;

    // 1. Encoding, size, version and chain id.
    if encode(block)?.len() > MAX_BLOCK_SIZE || header.version != PROTOCOL_VERSION || header.chain_id != chain.chain_id
    {
        return Err(BlockError::Encoding);
    }
    // 2. Parent and height.
    if header.prev_hash != chain.parent_hash || header.height != chain.height() {
        return Err(BlockError::Parent);
    }
    // 3. Timestamps.
    check_timestamp(header.timestamp, chain.timestamps, node_clock).map_err(BlockError::Timestamp)?;
    // 4. Draw, version, L, b and flags.
    if header.flags & !KNOWN_FLAGS != 0 {
        return Err(BlockError::Header("flags"));
    }
    let expected = expected_fields_at(store, chain, header.timestamp)?;
    let fields = [
        (header.table_id == expected.table_id, "table_id"),
        (header.table_version == expected.table_version, "table_version"),
        (header.difficulty_bits == expected.difficulty_bits, "difficulty_bits"),
        (header.rarity_bits == expected.rarity_bits, "rarity_bits"),
    ];
    if let Some((_, name)) = fields.iter().find(|(ok, _)| !ok) {
        return Err(BlockError::Header(name));
    }
    // 5. Transactions and tx_root (root first: it is cheap).
    if tx_root(&body.transactions)? != header.tx_root {
        return Err(BlockError::TxRoot);
    }
    // 6. Paid shares and share_root (the shares are replayed inside the run).
    if share_root(&body.share_payouts)? != header.share_root {
        return Err(BlockError::Shares("share_root"));
    }
    // 7. The winning ticket against the hash target: cheap, so it runs before any replay.
    let template_hash = header.template().hash()?;
    let t = ticket(&header.trace_digest, &template_hash);
    if !ticket_wins_block(&t, header.difficulty_bits, header.rarity_bits) {
        return Err(BlockError::Ticket);
    }
    // 8. Replay of the winning attempt: the node runs the table's engine itself.
    let seed = attempt_seed(&template_hash, &header.nonce);
    let replayed = replay
        .replay(header.table_id, header.table_version, &seed, header.rarity_bits)
        .map_err(|_| BlockError::Replay("engine"))?;
    if replayed.trace_digest != header.trace_digest {
        return Err(BlockError::Replay("trace digest differs from the replay"));
    }
    if !replayed.wins_block {
        return Err(BlockError::Replay("score below the rarity threshold"));
    }
    // 9. Execution: transactions, the shares of this round (replayed one by one), rewards; the state root must match.
    let executed = run(
        store,
        chain,
        &Run {
            miner: header.miner,
            timestamp: header.timestamp,
            table_id: header.table_id,
            round: RoundParams::of_block(header),
            transactions: &body.transactions,
            payouts: &body.share_payouts,
            assemble: None,
        },
        replay,
        trainer,
    )?;
    if executed.state_root != header.state_root {
        return Err(BlockError::StateRoot);
    }
    Ok(executed)
}

/// The checks of a block that need no state and no parent, cheapest first: the encoding and size, version, chain id, flags, the range of
/// L, the roots of the body against the header, and the public ticket against the header's own target. Every block that
/// [`validate_block`] accepts passes them with the same fields, so a node can run them before it stores or relays a block it cannot yet
/// execute (an orphan, or a block of a side branch).
pub fn check_block_cheap(chain_id: u32, block: &Block) -> Result<(), BlockError> {
    let header = &block.header;
    let body = &block.body;
    if header.version != PROTOCOL_VERSION || header.chain_id != chain_id || encode(block)?.len() > MAX_BLOCK_SIZE {
        return Err(BlockError::Encoding);
    }
    if header.flags & !KNOWN_FLAGS != 0 {
        return Err(BlockError::Header("flags"));
    }
    // The expected difficulty is clamped into [L_MIN, L_MAX] (`table_l`): a header outside it fails the field check of every node.
    if !(L_MIN..=L_MAX).contains(&header.difficulty_bits) {
        return Err(BlockError::Header("difficulty_bits"));
    }
    if tx_root(&body.transactions)? != header.tx_root {
        return Err(BlockError::TxRoot);
    }
    if share_root(&body.share_payouts)? != header.share_root {
        return Err(BlockError::Shares("share_root"));
    }
    let template_hash = header.template().hash()?;
    let t = ticket(&header.trace_digest, &template_hash);
    if !ticket_wins_block(&t, header.difficulty_bits, header.rarity_bits) {
        return Err(BlockError::Ticket);
    }
    Ok(())
}

/// Replays the winning attempt of a block and checks it against the header: the rarity half of the proof of work, which needs the table
/// engine and nothing else (step 8 of [`validate_block`]). Run after [`check_block_cheap`].
pub fn check_winning_attempt(block: &Block, replay: &dyn AttemptReplay) -> Result<(), BlockError> {
    let header = &block.header;
    let template_hash = header.template().hash()?;
    let seed = attempt_seed(&template_hash, &header.nonce);
    let replayed = replay
        .replay(header.table_id, header.table_version, &seed, header.rarity_bits)
        .map_err(|_| BlockError::Replay("engine"))?;
    if replayed.trace_digest != header.trace_digest {
        return Err(BlockError::Replay("trace digest differs from the replay"));
    }
    if !replayed.wins_block {
        return Err(BlockError::Replay("score below the rarity threshold"));
    }
    Ok(())
}

/// Completes a mined template into a block header (the nonce of the winning attempt goes in the clear).
#[must_use]
pub fn header_from_template(template: Template, trace_digest: Hash, nonce: [u8; 32]) -> BlockHeader {
    template.into_header(trace_digest, nonce)
}

/// The share root of an empty payout list.
pub const EMPTY_SHARE_ROOT: Hash = ZERO_HASH;
