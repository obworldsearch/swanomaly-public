//! Genesis (§6.11, §6.16, §6.21, §9.11, ADR 0005, ADR 0010, ADR 0013).
//!
//! Genesis sets the initial L, the full registry, the
//! founder's multisig policies and the testnet allocation; every other balance starts at zero.
//! The genesis block creates no subsidy (ADR 0005). Its `prev_hash` is the hash of a recent
//! Bitcoin block, which proves the chain did not exist before that block (ADR 0013).

use std::collections::{BTreeMap, BTreeSet};

use swanomaly_consensus::emission::locked;
use swanomaly_consensus::registry::validate_entry;
use swanomaly_primitives::address::protocol_accounts::{ALL, DEV_FUND, DEV_FUND_VESTING, TABLE_COUNCIL};
use swanomaly_primitives::block::{Block, BlockBody, BlockHeader};
use swanomaly_primitives::catalog::CATALOG;
use swanomaly_primitives::family::Family;
use swanomaly_primitives::hash::{Hash, ZERO_HASH};
use swanomaly_primitives::params::{
    BPS_DENOMINATOR, ERA_LENGTH, FAMILY_WEIGHT_BAND_MAX_BPS, FAMILY_WEIGHT_BAND_MIN_BPS, L_MAX, L_MIN,
    LOYALTY_BONUS_BPS, LOYALTY_BONUS_MAX, MODEL_MAX_DIM, MODEL_MAX_HIDDEN, PROTOCOL_VERSION, TESTNET_ALLOCATION,
    TRAIN_H_MAX, TRAIN_K_MAX, TRAINING_OFF, VESTING_DURATION_BLOCKS, VESTING_LOCKED_BPS,
};
use swanomaly_primitives::state::{
    Account, ChainTotals, DatasetRecord, DifficultyAnchor, FounderPayoutRecord, ModelParams, ModelRecord, TABLE_ACTIVE,
    TableState, TestnetParticipant, TokenomicsParams, TrainingParams, Vesting,
};
use swanomaly_primitives::transaction::{MultisigPolicy, TableEntry};
use swanomaly_primitives::{Address, Network};

use crate::exec::{founder_policy_floor, protocol, validate_policy};
use crate::store::{Overlay, StateKey, Store};

/// Everything genesis needs (§6.21).
#[derive(Debug, Clone)]
pub struct GenesisConfig {
    /// Network.
    pub network: Network,
    /// Genesis timestamp (Unix seconds).
    pub timestamp: u64,
    /// Hash of a recent Bitcoin block, used as `prev_hash`.
    pub bitcoin_block_hash: Hash,
    /// Initial L in bit units, from testnet measurements.
    pub initial_difficulty_bits: i64,
    /// The full registry.
    pub tables: Vec<TableEntry>,
    /// `DEV_FUND` policy (founder 2-of-3).
    pub dev_fund_policy: MultisigPolicy,
    /// Table Council policy (founder 2-of-3).
    pub table_council_policy: MultisigPolicy,
    /// Testnet-program payouts after conversion and scale-down: (linked mainnet address,
    /// cygnets). Each pays 10% at genesis with the normal maturity and vests 90% over 131,400
    /// blocks; each address can earn the loyalty bonus (brief F, ADR 0087).
    pub allocations: Vec<(Address, u64)>,
    /// Tokenomics genesis parameters, set by the founder (brief A.6, C.4, F; ADR 0087).
    pub tokenomics: TokenomicsParams,
    /// Devnet only: liquid balances for local experiments, counted against the testnet ceiling
    /// (ADR 0087). Rejected on testnet and mainnet.
    pub devnet_faucet: Vec<(Address, u64)>,
    /// The AI models the chain trains and when training starts (ADR 0142). Empty `models`: the chain trains nothing and the genesis
    /// state holds no model entry.
    pub training: TrainingGenesis,
    /// Where the Development Fund credits of every block go instead of `DEV_FUND` (ADR 0164). `None`: `DEV_FUND`, and the genesis state
    /// holds no payout record, so its root is the one it had before the rule.
    pub founder_payout: Option<Address>,
}

/// The genesis of one table's model (ADR 0142). The weights are given, not derived here: the state crate holds no model code, the
/// node computes them with `Model::init(shape, seed_hash)` of the integer network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelGenesis {
    /// The AI table.
    pub table_id: u32,
    /// Version of the training task.
    pub task_version: u32,
    /// Input features.
    pub dim: u16,
    /// Hidden units (0: logistic).
    pub hidden: u16,
    /// Fixed parameters of the steps.
    pub params: ModelParams,
    /// Initial weights, Q16.
    pub weights: Vec<i32>,
    /// The hash of the dataset file the model trains on, for a model on the real-data task (ADR 0149 part C): written to the state at
    /// genesis, so that the state root covers it. `None` for a model on the simulator task.
    pub data_hash: Option<Hash>,
}

/// What a genesis says about training (ADR 0142).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingGenesis {
    /// First height whose block trains; `TRAINING_OFF` for never.
    pub start_height: u64,
    /// The models, one per AI table at most.
    pub models: Vec<ModelGenesis>,
}

impl Default for TrainingGenesis {
    fn default() -> Self {
        TrainingGenesis { start_height: TRAINING_OFF, models: Vec::new() }
    }
}

/// Reasons a genesis configuration is rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GenesisError {
    /// A registry entry breaks a structural rule.
    #[error("table {0}: invalid registry entry")]
    InvalidTable(u32),
    /// Two entries share a table id.
    #[error("table {0}: duplicate")]
    DuplicateTable(u32),
    /// The genesis registers no table at all.
    #[error("the genesis registers no table")]
    NoTables,
    /// Mainnet and testnet register only catalog rows (§10; ADR 0131): the id and the code must agree with a row.
    #[error("table {0}: not a catalog row")]
    NotInCatalog(u32),
    /// Mainnet and testnet need real manifest, package and calibration hashes.
    #[error("table {0}: manifest, package or calibration hash is zero")]
    UnfilledHashes(u32),
    /// A mainnet genesis of the full catalogue needs every family inside the 2–8% band (§9.11, ADR 0010, ADR 0132).
    #[error("family weight band violated: {0:?}")]
    FamilyBand(Vec<FamilyWeight>),
    /// The payouts exceed the conversion pool, or payouts, their largest bonuses and the devnet
    /// faucet exceed the testnet ceiling.
    #[error("testnet payouts exceed the conversion pool or the testnet ceiling")]
    AllocationTotal,
    /// An address is allocated twice, a protocol account or a founder key is allocated, or an
    /// amount is zero (brief F.6: founder, team and fund addresses are excluded).
    #[error("duplicate, excluded or empty allocation")]
    BadAllocation,
    /// A tokenomics parameter is out of range.
    #[error("invalid tokenomics parameters")]
    InvalidTokenomics,
    /// A mainnet genesis does not carry the tokenomics of the brief (review F7).
    #[error("the mainnet tokenomics differ from the brief")]
    TokenomicsNotBrief,
    /// The founder's payout address is one of the protocol accounts (ADR 0164).
    #[error("the founder payout address is a protocol account")]
    PayoutIsProtocolAccount,
    /// A devnet faucet on testnet or mainnet.
    #[error("the faucet exists only on the devnet")]
    FaucetOutsideDevnet,
    /// A multisig policy is malformed.
    #[error("invalid multisig policy")]
    InvalidPolicy,
    /// A founder policy of a mainnet genesis is below the floor of ADR 0176.
    #[error(
        "a mainnet founder policy needs a threshold of at least 2, a spare key, no required key and no shared key half"
    )]
    WeakFounderPolicy,
    /// A model of the genesis is malformed: unknown table, bad shape, wrong number of weights or an out-of-range parameter.
    #[error("table {0}: invalid model")]
    InvalidModel(u32),
    /// Initial L outside [`L_MIN`, `L_MAX`].
    #[error("initial difficulty out of range")]
    Difficulty,
    /// Storage or encoding failure.
    #[error("state: {0}")]
    State(#[from] crate::StateError),
}

/// Share of total base weight held by one family, in basis points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FamilyWeight {
    /// Family.
    pub family: Family,
    /// Sum of base weights.
    pub weight: u64,
    /// Share of the total in basis points.
    pub bps: u64,
}

/// The share of the total base weight held by every family that has a table in `tables`, in family
/// order. This is the list published with a launch set (ADR 0132); empty when the total weight is zero.
#[must_use]
pub fn family_shares(tables: &[TableEntry]) -> Vec<FamilyWeight> {
    let total: u64 = tables.iter().map(|t| u64::from(t.base_weight)).sum();
    if total == 0 {
        return Vec::new();
    }
    let mut by_family: BTreeMap<[u8; 3], u64> = BTreeMap::new();
    for t in tables {
        *by_family.entry(t.family).or_default() += u64::from(t.base_weight);
    }
    let mut out: Vec<FamilyWeight> = by_family
        .into_iter()
        .filter_map(|(code, weight)| {
            let family = Family::from_code(core::str::from_utf8(&code).ok()?)?;
            Some(FamilyWeight { family, weight, bps: weight * BPS_DENOMINATOR / total })
        })
        .collect();
    out.sort_by_key(|f| f.family.ordinal());
    out
}

/// Families outside the 2–8% band of §9.11.
#[must_use]
pub fn family_band_violations(tables: &[TableEntry]) -> Vec<FamilyWeight> {
    family_shares(tables)
        .into_iter()
        .filter(|f| !(FAMILY_WEIGHT_BAND_MIN_BPS..=FAMILY_WEIGHT_BAND_MAX_BPS).contains(&f.bps))
        .collect()
}

/// Base weight of every table of the launch set (ADR 0135): the same for all, whatever the cost class and the family.
pub const LAUNCH_BASE_WEIGHT: u32 = 100;

/// Whether every table of `tables` has the same base weight (the launch set of ADR 0135 does).
#[must_use]
pub fn weights_are_equal(tables: &[TableEntry]) -> bool {
    tables.windows(2).all(|w| w[0].base_weight == w[1].base_weight)
}

/// Whether `entry` is a training-only model table of a genesis (ADR 0172): a base weight of 0 and a model that trains it.
#[must_use]
pub fn is_training_only(entry: &TableEntry, training: &TrainingGenesis) -> bool {
    entry.base_weight == 0 && training.models.iter().any(|m| m.table_id == entry.table_id)
}

/// Whether `tables` is the whole catalogue, the only genesis the family band applies to (ADR 0132).
#[must_use]
pub fn is_full_catalogue(tables: &[TableEntry]) -> bool {
    tables.len() == CATALOG.len()
}

/// Number of weights of a model of this layout (the layout of the integer network: a logistic model, or one `ReLU` layer then a logit).
#[must_use]
pub fn model_weights(dim: u16, hidden: u16) -> usize {
    let (d, h) = (usize::from(dim), usize::from(hidden));
    if h == 0 { d + 1 } else { h * d + h + h + 1 }
}

/// Checks the models of the genesis (ADR 0142): each on a registered table, once, with a layout inside the bounds, the right number of
/// weights and parameters in range.
fn check_training(config: &GenesisConfig) -> Result<(), GenesisError> {
    let mut seen = BTreeSet::new();
    for m in &config.training.models {
        let p = &m.params;
        let ok = config.tables.iter().any(|t| t.table_id == m.table_id)
            && seen.insert(m.table_id)
            && (1..=MODEL_MAX_DIM).contains(&m.dim)
            && m.hidden <= MODEL_MAX_HIDDEN
            && m.weights.len() == model_weights(m.dim, m.hidden)
            && (1..=TRAIN_K_MAX).contains(&p.k)
            && p.h <= TRAIN_H_MAX
            && p.lr_q16 > 0
            && p.clip > 0
            && (0..=65_536).contains(&p.baseline_q16);
        if !ok {
            return Err(GenesisError::InvalidModel(m.table_id));
        }
    }
    Ok(())
}

/// Range checks of the founder's tokenomics parameters (ADR 0087), and for a mainnet genesis their exact values: the ones of the brief, as
/// amended by ADR 0115, 0128 and 0147, which `TokenomicsParams::brief_defaults` reads from the frozen parameters. A mainnet genesis with other
/// values is refused; a change of these values is a change of tokenomics and needs an ADR the founder approves. This is a check of the
/// genesis builder, not a rule of the chain: no block is judged by it.
pub fn check_tokenomics_for(network: Network, t: &TokenomicsParams) -> Result<(), GenesisError> {
    check_tokenomics(t)?;
    if network == Network::Mainnet && *t != TokenomicsParams::brief_defaults(network) {
        return Err(GenesisError::TokenomicsNotBrief);
    }
    Ok(())
}

/// Range checks of the founder's tokenomics parameters (ADR 0087).
fn check_tokenomics(t: &TokenomicsParams) -> Result<(), GenesisError> {
    let bps = |v: u16| u64::from(v) <= BPS_DENOMINATOR;
    let ok = t.slow_start_blocks < ERA_LENGTH
        && bps(t.slow_start_initial_bps)
        && bps(t.founder_operations_bps)
        // The Development Fund never exceeds the subsidy, and the launch rate is never below the permanent one (ADR 0099).
        && t.dev_fund_bps <= t.launch_dev_fund_bps
        && u64::from(t.launch_dev_fund_bps) <= BPS_DENOMINATOR
        && t.launch_fund_blocks <= 64 * ERA_LENGTH
        // Keeps the vesting weight Σ v × D far below u128::MAX and the window inside the
        // 64-era schedule.
        && t.founder_vesting_blocks <= 64 * ERA_LENGTH
        && t.testnet_ceiling <= TESTNET_ALLOCATION
        && t.testnet_conversion_cap <= t.testnet_ceiling
        && t.testnet_tswnm_per_swnm > 0;
    if ok { Ok(()) } else { Err(GenesisError::InvalidTokenomics) }
}

fn check(config: &GenesisConfig) -> Result<(), GenesisError> {
    if !(L_MIN..=L_MAX).contains(&config.initial_difficulty_bits) {
        return Err(GenesisError::Difficulty);
    }
    let strict = config.network != Network::Devnet;
    // ADR 0172: a training-only model table (base weight 0 and a model) is never mined, so it has no engine: no catalogue row, no
    // package and no calibration to name.
    let training_only = |t: &TableEntry| is_training_only(t, &config.training);
    let mut ids = BTreeSet::new();
    for t in &config.tables {
        validate_entry(t).map_err(|_| GenesisError::InvalidTable(t.table_id))?;
        if !ids.insert(t.table_id) {
            return Err(GenesisError::DuplicateTable(t.table_id));
        }
        if strict
            && !training_only(t)
            && !CATALOG.iter().any(|r| {
                r.table_code().is_ok_and(|c| c.table_id() == t.table_id && c.code_bytes().is_ok_and(|b| b == t.code))
            })
        {
            return Err(GenesisError::NotInCatalog(t.table_id));
        }
        if strict
            && !training_only(t)
            && (t.manifest_hash == ZERO_HASH || t.package_hash == ZERO_HASH || t.calibration_commitment == ZERO_HASH)
        {
            return Err(GenesisError::UnfilledHashes(t.table_id));
        }
    }
    if config.tables.is_empty() {
        return Err(GenesisError::NoTables);
    }
    // ADR 0132 (FQ-250, option a): the 2–8% band holds for the full catalogue only. A launch set of
    // about a dozen tables cannot satisfy it; its weights are class weights and `genesis check`
    // prints the share of every family so it is published with the genesis.
    if config.network == Network::Mainnet && is_full_catalogue(&config.tables) {
        let v = family_band_violations(&config.tables);
        if !v.is_empty() {
            return Err(GenesisError::FamilyBand(v));
        }
    }
    check_tokenomics_for(config.network, &config.tokenomics)?;
    check_training(config)?;
    if let Some(payout) = &config.founder_payout
        && ALL.iter().chain([TABLE_COUNCIL, DEV_FUND_VESTING].iter()).any(|name| *payout == protocol(name))
    {
        return Err(GenesisError::PayoutIsProtocolAccount);
    }
    if config.network != Network::Devnet && !config.devnet_faucet.is_empty() {
        return Err(GenesisError::FaucetOutsideDevnet);
    }
    // Brief F.6: protocol accounts, the founder's own keys and his payout address never receive testnet payouts (review F6). Team
    // and testnet-fund addresses are excluded by the off-chain ledger before the list is frozen.
    let excluded: BTreeSet<Address> = ALL
        .iter()
        .chain([TABLE_COUNCIL, DEV_FUND_VESTING].iter())
        .map(|n| protocol(n))
        .chain(
            [&config.dev_fund_policy, &config.table_council_policy]
                .iter()
                .flat_map(|p| p.keys.iter().map(Address::from_auth_key)),
        )
        .chain(config.founder_payout)
        .collect();
    let mut seen = BTreeSet::new();
    let (mut payouts, mut faucet): (u128, u128) = (0, 0);
    for (address, amount) in &config.allocations {
        if *amount == 0 || !seen.insert(*address) || excluded.contains(address) {
            return Err(GenesisError::BadAllocation);
        }
        payouts += u128::from(*amount);
    }
    for (address, amount) in &config.devnet_faucet {
        if *amount == 0 || !seen.insert(*address) || excluded.contains(address) {
            return Err(GenesisError::BadAllocation);
        }
        faucet += u128::from(*amount);
    }
    let t = &config.tokenomics;
    // Payouts fit the conversion pool; with their largest bonuses and the faucet they fit the
    // ceiling, so the loyalty bonuses minted at block 64,800 can never break it (brief F.1, F.3).
    let largest_bonuses = payouts * u128::from(LOYALTY_BONUS_BPS) / u128::from(BPS_DENOMINATOR);
    if payouts > u128::from(t.testnet_conversion_cap)
        || largest_bonuses > u128::from(LOYALTY_BONUS_MAX)
        || payouts + largest_bonuses + faucet > u128::from(t.testnet_ceiling)
    {
        return Err(GenesisError::AllocationTotal);
    }
    for p in [&config.dev_fund_policy, &config.table_council_policy] {
        validate_policy(p).map_err(|_| GenesisError::InvalidPolicy)?;
        // ADR 0176: a mainnet never starts with a founder policy that one lost or stolen key can freeze or take.
        if config.network == Network::Mainnet && !founder_policy_floor(p) {
            return Err(GenesisError::WeakFounderPolicy);
        }
    }
    Ok(())
}

/// The genesis block, its hash and the genesis state.
#[derive(Debug, Clone)]
pub struct Genesis {
    /// Genesis block (height 0).
    pub block: Block,
    /// Its hash.
    pub hash: Hash,
    /// State after genesis.
    pub store: Store,
}

/// Builds the genesis state and block.
pub fn build(config: &GenesisConfig) -> Result<Genesis, GenesisError> {
    check(config)?;
    let mut store = Store::new();
    let mut o = Overlay::new(&store);
    o.put(StateKey::tokenomics(), &config.tokenomics)?;
    for (address, amount) in &config.allocations {
        // Brief F.4: 10% at genesis with the normal 720-block maturity, 90% linear over 131,400
        // blocks. The account holds the whole payout; the vesting and the maturing credit hold
        // back what is not yet spendable.
        let vesting = Vesting {
            allocation: *amount,
            start_height: 0,
            locked_bps_at_start: VESTING_LOCKED_BPS,
            duration_blocks: VESTING_DURATION_BLOCKS,
        };
        let at_genesis = *amount - locked(&vesting, 0);
        o.set_account(address, &Account { balance: 0, nonce: 0, multisig: None, vesting: Some(vesting) })?;
        o.credit_maturing(address, at_genesis, 0)?;
        o.credit(address, *amount - at_genesis)?;
        o.put(StateKey::testnet_participant(address), &TestnetParticipant { payout: *amount, periods: 0, bonus: 0 })?;
    }
    for (address, amount) in &config.devnet_faucet {
        o.credit(address, *amount)?;
    }
    for (name, policy) in [
        (DEV_FUND, &config.dev_fund_policy),
        // The vesting account answers to the same founder 2-of-3 policy (brief C.6).
        (DEV_FUND_VESTING, &config.dev_fund_policy),
        (TABLE_COUNCIL, &config.table_council_policy),
    ] {
        o.set_account(&protocol(name), &Account { multisig: Some(policy.clone()), ..Account::default() })?;
    }
    if let Some(address) = config.founder_payout {
        o.put(StateKey::founder_payout(), &FounderPayoutRecord { address })?;
    }
    for entry in &config.tables {
        let mut entry = entry.clone();
        entry.activation_height = 0;
        o.set_table(&TableState { entry, status: TABLE_ACTIVE, c_t: 0, u_t: 0, sponsored_weight: 0 })?;
    }
    if !config.training.models.is_empty() {
        o.put(StateKey::training_params(), &TrainingParams { start_height: config.training.start_height })?;
        for m in &config.training.models {
            let record = ModelRecord {
                task_version: m.task_version,
                version: 0,
                dim: m.dim,
                hidden: m.hidden,
                params: m.params,
                weights: m.weights.clone(),
            };
            o.put(StateKey::model(m.table_id), &record)?;
            if let Some(hash) = m.data_hash {
                o.put(StateKey::dataset(m.table_id), &DatasetRecord { hash })?;
            }
        }
    }
    o.put(
        StateKey::difficulty_anchor(),
        &DifficultyAnchor { height: 1, l: config.initial_difficulty_bits, parent_timestamp: config.timestamp },
    )?;
    o.set_chain_totals(&ChainTotals::default())?;
    let changes = o.into_changes();
    store.commit(changes)?;

    let header = BlockHeader {
        version: PROTOCOL_VERSION,
        chain_id: config.network.chain_id(),
        height: 0,
        prev_hash: config.bitcoin_block_hash,
        timestamp: config.timestamp,
        table_id: 0,
        table_version: 0,
        difficulty_bits: config.initial_difficulty_bits,
        rarity_bits: 0,
        flags: 0,
        tx_root: ZERO_HASH,
        share_root: ZERO_HASH,
        state_root: store.root(),
        miner: Address([0; 21]),
        trace_digest: ZERO_HASH,
        nonce: [0; 32],
    };
    let body = BlockBody { transactions: Vec::new(), share_payouts: Vec::new() };
    let hash = header.hash().map_err(crate::StateError::from)?;
    Ok(Genesis { block: Block { header, body }, hash, store })
}
