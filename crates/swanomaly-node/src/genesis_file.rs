//! Genesis file format (§6.21, ADR 0014): JSON with hex for binary fields and Bech32m for
//! addresses. `swanomaly-node genesis export-devnet` writes a complete example.

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};

use swanomaly_primitives::state::{ModelParams, TokenomicsParams};
use swanomaly_primitives::transaction::{AuthKey, ML_DSA_65_PUBLIC_KEY_LEN, MultisigPolicy, TableEntry};
use swanomaly_primitives::{Address, Network};
use swanomaly_state::genesis::{GenesisConfig, ModelGenesis, TrainingGenesis};

/// A table entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableFile {
    /// `table_id`.
    pub table_id: u32,
    /// Version.
    pub version: u32,
    /// Code, e.g. `ATM-11`.
    pub code: String,
    /// Public name.
    pub public_name: String,
    /// Family code.
    pub family: String,
    /// Sigil index.
    pub sigil: u16,
    /// `S`, `M` or `L`.
    pub cost_class: String,
    /// Base weight.
    pub base_weight: u32,
    /// `α_t` in Q16.16.
    pub alpha_q16: u32,
    /// Bit units.
    pub cal_min: i64,
    /// Bit units.
    pub cal_max: i64,
    /// Static work offset, bit units (ADR 0118); 0 when absent.
    #[serde(default)]
    pub work_offset: i64,
    /// Hex.
    pub manifest_hash: String,
    /// Hex.
    pub package_hash: String,
    /// Hex.
    pub calibration_commitment: String,
}

/// A multisig policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyFile {
    /// Threshold.
    pub threshold: u8,
    /// Keys as text: `hybrid:` and the hex of the Ed25519 key and the ML-DSA-65 key (the founder policies of ADR 0144, D1: about 3,970
    /// characters per key), or 64 hex characters for an Ed25519-only key.
    pub keys: Vec<String>,
    /// Indexes that must always sign.
    pub required: Vec<u8>,
}

/// A testnet allocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllocationFile {
    /// Bech32m address.
    pub address: String,
    /// Cygnets.
    pub amount: u64,
}

/// The genesis file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenesisFile {
    /// `mainnet`, `testnet` or `devnet`.
    pub network: String,
    /// Unix seconds.
    pub timestamp: u64,
    /// Hex, the anchoring Bitcoin block hash.
    pub bitcoin_block_hash: String,
    /// Bit units.
    pub initial_difficulty_bits: i64,
    /// Full registry.
    pub tables: Vec<TableFile>,
    /// `DEV_FUND` policy.
    pub dev_fund_policy: PolicyFile,
    /// Table Council policy.
    pub table_council_policy: PolicyFile,
    /// Testnet-program payouts (ADR 0087).
    pub allocations: Vec<AllocationFile>,
    /// Tokenomics genesis parameters set by the founder (ADR 0087); absent means the brief's
    /// defaults for the network.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokenomics: Option<TokenomicsFile>,
    /// Devnet only: liquid faucet balances (ADR 0087).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devnet_faucet: Vec<AllocationFile>,
    /// The AI models the chain trains and when (ADR 0142); absent means the chain trains nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub training: Option<TrainingFile>,
    /// The founder's own wallet address: the Development Fund credits of every block go there instead of `DEV_FUND` (ADR 0164). Absent: `DEV_FUND`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub founder_payout: Option<String>,
}

/// Training genesis parameters (ADR 0142).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingFile {
    /// First height whose block trains; `18446744073709551615` (`u64::MAX`) means never.
    pub start_height: u64,
    /// One model per AI table.
    pub models: Vec<ModelFile>,
    /// The dataset file of every table whose model is on the real-data task (ADR 0146): the hash the node checks the file against. It is
    /// written by `genesis set-real-data` and checked by `genesis check`; the consensus itself pins the same hashes in the build
    /// (`swanomaly-mined-train::real::PINNED`), so this list is the operator-visible declaration of which files the genesis was built for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub real_data: Vec<RealDataPin>,
}

/// The pinned dataset file of one table (ADR 0146).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealDataPin {
    /// The AI table.
    pub table_id: u32,
    /// Hex of `tagged_hash("swanomaly/v1/real-data", file bytes)`.
    pub hash: String,
}

/// Which tables go onto their real-data file and with which layout, `K` and learning rate (`genesis set-real-data --profile`).
#[derive(Debug, Clone, Deserialize)]
pub struct RealProfile {
    /// One entry per table moved; a table that is not here keeps its simulator task.
    pub tables: Vec<RealProfileTable>,
}

/// One table of a [`RealProfile`].
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RealProfileTable {
    /// The AI table.
    pub table_id: u32,
    /// Hidden units, 0 for the logistic model.
    pub hidden: u16,
    /// Training records per block step.
    pub k: u16,
    /// Learning rate, Q16.
    pub lr_q16: i64,
}

/// The genesis of one table's model (ADR 0142).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFile {
    /// The AI table.
    pub table_id: u32,
    /// Version of the training task.
    pub task_version: u32,
    /// Input features.
    pub dim: u16,
    /// Hidden units (0: logistic).
    pub hidden: u16,
    /// Training seeds per block step.
    pub k: u16,
    /// Held-out seeds per block.
    pub h: u16,
    /// Learning rate, Q16.
    pub lr_q16: i64,
    /// Largest norm of the mean gradient of a step.
    pub clip: i64,
    /// Constant the held-out score is compared with, Q16.
    pub baseline_q16: i64,
    /// Initial weights, Q16.
    pub weights: Vec<i32>,
}

impl From<&TrainingGenesis> for TrainingFile {
    fn from(t: &TrainingGenesis) -> Self {
        TrainingFile {
            start_height: t.start_height,
            models: t
                .models
                .iter()
                .map(|m| ModelFile {
                    table_id: m.table_id,
                    task_version: m.task_version,
                    dim: m.dim,
                    hidden: m.hidden,
                    k: m.params.k,
                    h: m.params.h,
                    lr_q16: m.params.lr_q16,
                    clip: m.params.clip,
                    baseline_q16: m.params.baseline_q16,
                    weights: m.weights.clone(),
                })
                .collect(),
            real_data: t
                .models
                .iter()
                .filter_map(|m| m.data_hash.map(|h| RealDataPin { table_id: m.table_id, hash: hex::encode(h) }))
                .collect(),
        }
    }
}

impl From<&TrainingFile> for TrainingGenesis {
    fn from(t: &TrainingFile) -> Self {
        TrainingGenesis {
            start_height: t.start_height,
            models: t
                .models
                .iter()
                .map(|m| ModelGenesis {
                    table_id: m.table_id,
                    task_version: m.task_version,
                    dim: m.dim,
                    hidden: m.hidden,
                    params: ModelParams {
                        k: m.k,
                        h: m.h,
                        lr_q16: m.lr_q16,
                        clip: m.clip,
                        baseline_q16: m.baseline_q16,
                    },
                    weights: m.weights.clone(),
                    data_hash: (m.task_version == swanomaly_mined_train::chain::TASK_VERSION_REAL)
                        .then(|| t.real_data.iter().find(|p| p.table_id == m.table_id))
                        .flatten()
                        .and_then(|p| hex::decode(&p.hash).ok())
                        .and_then(|b| <[u8; 32]>::try_from(b).ok()),
                })
                .collect(),
        }
    }
}

/// Tokenomics genesis parameters (brief A.6, C.4, F.1, F.3; ADR 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenomicsFile {
    /// Slow-start length in blocks.
    pub slow_start_blocks: u64,
    /// Subsidy at the start of the ramp, basis points.
    pub slow_start_initial_bps: u16,
    /// Operations share of each Development Fund credit, basis points.
    pub founder_operations_bps: u16,
    /// Vesting length of the rest, blocks.
    pub founder_vesting_blocks: u64,
    /// Testnet program ceiling, cygnets.
    pub testnet_ceiling: u64,
    /// Testnet conversion pool, cygnets.
    pub testnet_conversion_cap: u64,
    /// tSWNM per SWNM.
    pub testnet_tswnm_per_swnm: u64,
    /// Permanent Development Fund share of the subsidy, basis points.
    pub dev_fund_bps: u16,
    /// Development Fund share during the launch fund, basis points.
    pub launch_dev_fund_bps: u16,
    /// Length of the launch fund, blocks.
    pub launch_fund_blocks: u64,
}

impl From<TokenomicsParams> for TokenomicsFile {
    fn from(t: TokenomicsParams) -> Self {
        TokenomicsFile {
            slow_start_blocks: t.slow_start_blocks,
            slow_start_initial_bps: t.slow_start_initial_bps,
            founder_operations_bps: t.founder_operations_bps,
            founder_vesting_blocks: t.founder_vesting_blocks,
            testnet_ceiling: t.testnet_ceiling,
            testnet_conversion_cap: t.testnet_conversion_cap,
            testnet_tswnm_per_swnm: t.testnet_tswnm_per_swnm,
            dev_fund_bps: t.dev_fund_bps,
            launch_dev_fund_bps: t.launch_dev_fund_bps,
            launch_fund_blocks: t.launch_fund_blocks,
        }
    }
}

impl From<TokenomicsFile> for TokenomicsParams {
    fn from(t: TokenomicsFile) -> Self {
        TokenomicsParams {
            slow_start_blocks: t.slow_start_blocks,
            slow_start_initial_bps: t.slow_start_initial_bps,
            founder_operations_bps: t.founder_operations_bps,
            founder_vesting_blocks: t.founder_vesting_blocks,
            testnet_ceiling: t.testnet_ceiling,
            testnet_conversion_cap: t.testnet_conversion_cap,
            testnet_tswnm_per_swnm: t.testnet_tswnm_per_swnm,
            dev_fund_bps: t.dev_fund_bps,
            launch_dev_fund_bps: t.launch_dev_fund_bps,
            launch_fund_blocks: t.launch_fund_blocks,
        }
    }
}

fn fixed<const N: usize>(s: &str, what: &str) -> anyhow::Result<[u8; N]> {
    let v = hex::decode(s).with_context(|| format!("{what}: not hex"))?;
    v.try_into().map_err(|_| anyhow!("{what}: expected {N} bytes"))
}

fn network_name(n: Network) -> &'static str {
    match n {
        Network::Mainnet => "mainnet",
        Network::Testnet => "testnet",
        Network::Devnet => "devnet",
    }
}

/// A policy key in the genesis file: an Ed25519 key is 64 hex characters (the format of the founder
/// keys); a hybrid key (ADR 0134) is `hybrid:` then the hex of the Ed25519 key and the ML-DSA-65 key.
fn key_text(k: &AuthKey) -> String {
    match k {
        AuthKey::Ed25519(e) => hex::encode(e),
        AuthKey::Hybrid { ed25519, ml_dsa_65 } => {
            format!("hybrid:{}{}", hex::encode(ed25519), hex::encode(ml_dsa_65.as_slice()))
        }
    }
}

fn key_from_text(s: &str) -> anyhow::Result<AuthKey> {
    let Some(body) = s.strip_prefix("hybrid:") else {
        return Ok(AuthKey::Ed25519(fixed::<32>(s, "policy key")?));
    };
    let (ed, ml) = body.split_at_checked(64).ok_or_else(|| anyhow!("policy key: hybrid key too short"))?;
    Ok(AuthKey::Hybrid {
        ed25519: fixed::<32>(ed, "policy key")?,
        ml_dsa_65: Box::new(fixed::<{ ML_DSA_65_PUBLIC_KEY_LEN }>(ml, "policy key")?),
    })
}

fn policy_file(p: &MultisigPolicy) -> PolicyFile {
    PolicyFile { threshold: p.threshold, keys: p.keys.iter().map(key_text).collect(), required: p.required.clone() }
}

fn policy(p: &PolicyFile) -> anyhow::Result<MultisigPolicy> {
    Ok(MultisigPolicy {
        threshold: p.threshold,
        keys: p.keys.iter().map(|k| key_from_text(k)).collect::<anyhow::Result<_>>()?,
        required: p.required.clone(),
    })
}

const CLASSES: [&str; 3] = ["S", "M", "L"];

impl GenesisFile {
    /// From a configuration.
    #[must_use]
    pub fn from_config(c: &GenesisConfig) -> GenesisFile {
        let n = c.network;
        GenesisFile {
            network: network_name(n).into(),
            timestamp: c.timestamp,
            bitcoin_block_hash: hex::encode(c.bitcoin_block_hash),
            initial_difficulty_bits: c.initial_difficulty_bits,
            tables: GenesisFile::from_config_tables(&c.tables),
            dev_fund_policy: policy_file(&c.dev_fund_policy),
            table_council_policy: policy_file(&c.table_council_policy),
            allocations: c
                .allocations
                .iter()
                .map(|(a, amount)| AllocationFile { address: a.encode(n).unwrap_or_default(), amount: *amount })
                .collect(),
            tokenomics: Some(c.tokenomics.into()),
            devnet_faucet: c
                .devnet_faucet
                .iter()
                .map(|(a, amount)| AllocationFile { address: a.encode(n).unwrap_or_default(), amount: *amount })
                .collect(),
            training: (!c.training.models.is_empty()).then(|| TrainingFile::from(&c.training)),
            founder_payout: c.founder_payout.and_then(|a| a.encode(n).ok()),
        }
    }

    /// To a configuration (structure only; `genesis::build` runs the consensus checks).
    pub fn to_config(&self) -> anyhow::Result<GenesisConfig> {
        let network = match self.network.as_str() {
            "mainnet" => Network::Mainnet,
            "testnet" => Network::Testnet,
            "devnet" => Network::Devnet,
            other => bail!("unknown network `{other}`"),
        };
        let tables = self
            .tables
            .iter()
            .map(|t| {
                Ok(TableEntry {
                    table_id: t.table_id,
                    version: t.version,
                    code: t.code.as_bytes().try_into().map_err(|_| anyhow!("table {}: code", t.table_id))?,
                    public_name: t.public_name.clone(),
                    family: t.family.as_bytes().try_into().map_err(|_| anyhow!("table {}: family", t.table_id))?,
                    sigil: t.sigil,
                    cost_class: u8::try_from(
                        CLASSES.iter().position(|c| *c == t.cost_class).ok_or_else(|| anyhow!("cost class"))?,
                    )?,
                    base_weight: t.base_weight,
                    alpha_q16: t.alpha_q16,
                    cal_min: t.cal_min,
                    cal_max: t.cal_max,
                    work_offset: t.work_offset,
                    manifest_hash: fixed(&t.manifest_hash, "manifest_hash")?,
                    package_hash: fixed(&t.package_hash, "package_hash")?,
                    calibration_commitment: fixed(&t.calibration_commitment, "calibration_commitment")?,
                    activation_height: 0,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let decode = |list: &[AllocationFile]| {
            list.iter()
                .map(|a| {
                    Ok((Address::decode(&a.address, network).map_err(|e| anyhow!("{}: {e}", a.address))?, a.amount))
                })
                .collect::<anyhow::Result<Vec<_>>>()
        };
        let allocations = decode(&self.allocations)?;
        let devnet_faucet = decode(&self.devnet_faucet)?;
        Ok(GenesisConfig {
            network,
            timestamp: self.timestamp,
            bitcoin_block_hash: fixed(&self.bitcoin_block_hash, "bitcoin_block_hash")?,
            initial_difficulty_bits: self.initial_difficulty_bits,
            tables,
            dev_fund_policy: policy(&self.dev_fund_policy)?,
            table_council_policy: policy(&self.table_council_policy)?,
            allocations,
            tokenomics: self.tokenomics.map_or_else(|| TokenomicsParams::brief_defaults(network), Into::into),
            devnet_faucet,
            training: self.training.as_ref().map_or_else(TrainingGenesis::default, TrainingGenesis::from),
            founder_payout: self
                .founder_payout
                .as_deref()
                .map(|a| Address::decode(a, network).map_err(|e| anyhow!("founder_payout {a}: {e}")))
                .transpose()?,
        })
    }
}

/// The seven launch tables (ADR 0157, which replaces the twelve of ADR 0135, 0150, 0155 and 0156, plus SWX-04 under ADR 0166): the tables whose AI task beats its
/// baseline on real public data, by catalogue code.
pub const LAUNCH_TABLES: [&str; 7] = ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"];

/// Public keys of the founder's two multisig policies (2 of 3, slots A, B and C), as in the genesis file. ADR 0144 (D1): every key is a
/// **hybrid** key, written `hybrid:` followed by the hex of the Ed25519 key (64 characters) and of the ML-DSA-65 key (3,904 characters), one
/// line of about 3,970 characters per key; six keys in all, with six distinct ML-DSA-65 keys. `swanomaly-founder keygen` makes the keys and
/// `swanomaly-founder founder-keys` writes this file. A 64-character Ed25519 key is still read (devnet and old files), and `genesis check`
/// then says so. Public keys only; the secret keys never come near this tool.
#[derive(Debug, Clone, Deserialize)]
pub struct FounderKeys {
    /// Development Fund.
    pub dev_fund: Vec<String>,
    /// Table Council.
    pub table_council: Vec<String>,
}

/// The difficulty, in whole bits, a mainnet launch template starts at (ADR 0160, an internal working paper). The founder can still change it
/// with `genesis set-difficulty` before signing.
pub const MAINNET_START_DIFFICULTY_BITS: i64 = 17;

impl GenesisFile {
    /// Set the difficulty the chain starts at, in whole bits (SPEC §6.8). The chain adjusts from it block by block (ASERT), so this only
    /// decides how the first hours look: `tools/launch-difficulty-sim.py` and an internal working paper. It must lie
    /// inside the consensus range, 12 to 160 bits. A refused call leaves the file untouched.
    pub fn set_initial_difficulty(&mut self, bits: u32) -> anyhow::Result<()> {
        use swanomaly_primitives::params::{BIT_UNIT, L_MAX, L_MIN};
        let units = i64::from(bits) * BIT_UNIT;
        anyhow::ensure!(
            (L_MIN..=L_MAX).contains(&units),
            "the initial difficulty must be between {} and {} bits",
            L_MIN / BIT_UNIT,
            L_MAX / BIT_UNIT
        );
        self.initial_difficulty_bits = units;
        Ok(())
    }

    /// Set the genesis time (Unix seconds) and the anchoring Bitcoin block hash (SPEC §6.21: the hash of a recent Bitcoin
    /// block proves the chain did not exist before it). The hash is 32 bytes of hex and not zero; the time is not zero.
    /// A refused call leaves the file untouched.
    pub fn set_launch(&mut self, timestamp: u64, bitcoin_block_hash: &str) -> anyhow::Result<()> {
        anyhow::ensure!(timestamp != 0, "the genesis time must not be zero");
        let hash = fixed::<32>(bitcoin_block_hash, "Bitcoin block hash")?;
        anyhow::ensure!(hash != [0; 32], "the Bitcoin block hash must not be zero");
        self.timestamp = timestamp;
        self.bitcoin_block_hash = hex::encode(hash);
        Ok(())
    }
}

/// Why an ML-DSA-65 public key is obviously degenerate, or `None` (gate 4 of ADR 0144, finding N3). FIPS 204 decodes any 1,952 bytes, so the
/// consensus accepts every key; but a key whose `t1` is zero (or constant, or whose rows repeat) is not the output of key generation and is
/// forgeable by anyone. A genesis file carries no seed, so this structural check is all that can be done here; `swanomaly-founder
/// founder-keys --check-seed` regenerates each key from its seed. The same rule as `swanomaly_founder::degenerate_ml_dsa_key` (this crate
/// does not depend on the founder tool). A LAUNCH-TOOL check, not a consensus rule.
fn degenerate_ml_dsa_key(key: &[u8; 1952]) -> Option<String> {
    let (rho, t1) = key.split_at(32);
    if rho.iter().all(|b| *b == 0) {
        return Some("rho is all zero".to_owned());
    }
    let rows: Vec<&[u8]> = t1.chunks(320).collect();
    for (i, row) in rows.iter().enumerate() {
        if let Some(first) = row.first()
            && row.iter().all(|b| b == first)
        {
            return Some(format!("row {i} of t1 is the constant byte {first:#04x}"));
        }
        if let Some(j) = rows.iter().take(i).position(|earlier| earlier == row) {
            return Some(format!("rows {j} and {i} of t1 are identical"));
        }
    }
    None
}

/// What is wrong with the six founder keys, in plain words (ADR 0144, decision D1); empty when they are right. Not a consensus rule: the
/// consensus accepts any valid policy. This is the launch checklist: each policy is 2 of 3, every key is hybrid with a valid Ed25519 half
/// and an ML-DSA-65 half that is not obviously degenerate, and no Ed25519 half and no ML-DSA-65 half appears twice among the six (a
/// repeated key would let one device stand for two of the three).
#[must_use]
pub fn founder_key_problems(dev_fund: &MultisigPolicy, table_council: &MultisigPolicy) -> Vec<String> {
    let mut problems = Vec::new();
    let named = [("dev_fund", dev_fund), ("table_council", table_council)];
    for (name, p) in named {
        if p.threshold != 2 || p.keys.len() != 3 || !p.required.is_empty() {
            problems.push(format!(
                "{name} is {} of {} (with {} required), 2 of 3 with none required is expected",
                p.threshold,
                p.keys.len(),
                p.required.len()
            ));
        }
    }
    let all: Vec<(&str, usize, &AuthKey)> =
        named.iter().flat_map(|(name, p)| p.keys.iter().enumerate().map(move |(i, k)| (*name, i, k))).collect();
    for (name, i, k) in &all {
        match k {
            AuthKey::Ed25519(_) => problems.push(format!("{name} key {i} is an Ed25519-only key, not a hybrid key")),
            AuthKey::Hybrid { ml_dsa_65, .. } => {
                if let Some(why) = degenerate_ml_dsa_key(ml_dsa_65) {
                    problems.push(format!(
                        "{name} key {i}: the ML-DSA-65 half is degenerate ({why}): anyone could forge it"
                    ));
                }
            }
        }
    }
    for (n, (name, i, k)) in all.iter().enumerate() {
        for (other_name, j, other) in all.iter().skip(n + 1) {
            let same = match (k, other) {
                (AuthKey::Ed25519(a), AuthKey::Ed25519(b)) => a == b,
                (AuthKey::Hybrid { ed25519: a, ml_dsa_65: x }, AuthKey::Hybrid { ed25519: b, ml_dsa_65: y }) => {
                    a == b || x == y
                }
                _ => false,
            };
            if same {
                problems.push(format!(
                    "{name} key {i} and {other_name} key {j} share a key half: six distinct keys are required"
                ));
            }
        }
    }
    problems
}

impl GenesisFile {
    /// The line `genesis check` prints for the founder payout address (ADR 0164): the address, or the words that it is not set. It cannot be
    /// changed after the launch, and a file with another valid address passes every other check (review 2026-12-19, G-1).
    pub fn founder_payout_line(&self) -> anyhow::Result<String> {
        Ok(match &self.founder_payout {
            Some(address) => format!(
                "founder payout address {address} (irreversible after the launch: compare it with the wallet of the founder)"
            ),
            None => "founder payout address NOT SET".to_owned(),
        })
    }

    /// `founder_key_problems` of the two policies of this file.
    pub fn founder_key_problems(&self) -> anyhow::Result<Vec<String>> {
        Ok(founder_key_problems(&policy(&self.dev_fund_policy)?, &policy(&self.table_council_policy)?))
    }
}

/// What a launch template still lacks before it can be signed, in plain words.
#[must_use]
pub fn launch_template_todo(file: &GenesisFile) -> Vec<String> {
    let zero = |s: &str| s.bytes().all(|b| b == b'0');
    let mut todo = Vec::new();
    for t in file.tables.iter().filter(|t| t.base_weight > 0) {
        let mut missing = Vec::new();
        if zero(&t.package_hash) {
            missing.push("signed package (package_hash)");
        }
        if zero(&t.manifest_hash) {
            missing.push("manifest_hash");
        }
        if zero(&t.calibration_commitment) {
            missing.push("calibration commitment");
        }
        if !missing.is_empty() {
            todo.push(format!("table {}: {}", t.code, missing.join(", ")));
        }
    }
    if file.timestamp == 0 {
        todo.push("genesis time (timestamp)".into());
    }
    if zero(&file.bitcoin_block_hash) {
        todo.push("anchoring Bitcoin block hash".into());
    }
    // A mainnet file at the 12-bit minimum was not made from the template (it starts at 17 bits, ADR 0160): say so, the first hours would be a burst.
    if file.network == "mainnet" && file.initial_difficulty_bits == swanomaly_primitives::params::L_MIN {
        todo.push("initial difficulty (the 12-bit minimum: the launch template starts at 17 bits, ADR 0160; genesis set-difficulty)".into());
    }
    todo
}

impl GenesisFile {
    /// The tables whose registry ceiling (`cal_max`) is above the end of the calibrated curve compiled into this build. For such a
    /// table the difficulty can ask for a rarity that no engine can answer, and the chain waits until the stall relief brings it
    /// down (the testnet stops of 2026-12-14 and 2026-12-15, ADR 0150 point 4). A table with no compiled curve is not listed. The
    /// devnet is exempt: its ceilings are the documented placeholder range of the template and no value rides on it.
    #[must_use]
    pub fn curve_ceiling_problems(&self) -> Vec<String> {
        if self.network == "devnet" {
            return Vec::new();
        }
        self.tables
            .iter()
            .filter_map(|t| {
                let end = crate::calibration::reference_curve_max(t.table_id, t.version)?;
                (t.cal_max > end).then(|| {
                    format!(
                        "table {} v{}: cal_max {} is above the end of its calibrated curve ({end})",
                        t.code, t.version, t.cal_max
                    )
                })
            })
            .collect()
    }

    /// ADR 0167 (option B): the tables whose commitment is not the curve this build replays with, or that this build has no curve for. The devnet
    /// is exempt (its commitments are placeholders and no value rides on it). `genesis check` refuses a testnet or mainnet genesis that lists any.
    #[must_use]
    pub fn commitment_problems(&self) -> Vec<String> {
        if self.network == "devnet" {
            return Vec::new();
        }
        self.tables
            .iter()
            // ADR 0172: a table with a base weight of 0 is never drawn, so it has no curve to commit to.
            .filter(|t| t.base_weight > 0)
            .filter_map(|t| {
                let committed: [u8; 32] =
                    hex::decode(&t.calibration_commitment).ok().and_then(|b| b.try_into().ok())?;
                crate::calibration::entry_problem(t.table_id, t.version, &t.code, &committed)
            })
            .collect()
    }

    /// A genesis template of the seven launch tables (ADR 0135 for the equal weights, ADR 0157 and ADR 0166 for the list): every table at the same base weight, the founder's
    /// two 2-of-3 policies, the tokenomics defaults of `network`. Everything that only a real ceremony, a signed
    /// package or a calibration campaign can give is left at zero, so `genesis check` refuses the file until it is
    /// filled in: a template cannot be signed by mistake.
    pub fn launch_template(network: Network, keys: &FounderKeys) -> anyhow::Result<GenesisFile> {
        use swanomaly_primitives::catalog::CATALOG;
        use swanomaly_primitives::params::{BIT_UNIT, L_MIN};
        use swanomaly_state::genesis::LAUNCH_BASE_WEIGHT;
        anyhow::ensure!(network != Network::Devnet, "a launch template is for the testnet or the mainnet");
        // Placeholder calibration range, the devnet's: the real curves need a campaign of at least 10^6 attempts per table (E3, ADR 0145).
        let (lo, hi) = (8 * BIT_UNIT, 40 * BIT_UNIT);
        let mut entries = Vec::with_capacity(LAUNCH_TABLES.len());
        for code in LAUNCH_TABLES {
            let row =
                CATALOG.iter().find(|r| r.code == code).ok_or_else(|| anyhow!("{code} is not in the catalogue"))?;
            let mut entry = row.genesis_entry(lo, hi).map_err(|e| anyhow!("{code}: {e}"))?;
            // The ceiling of a table is the end of its installed curve, never above (ADR 0150 point 4).
            if let Some(end) = crate::calibration::reference_curve_max(entry.table_id, entry.version) {
                entry.cal_max = entry.cal_max.min(end);
            }
            entry.base_weight = LAUNCH_BASE_WEIGHT;
            entries.push(entry);
        }
        let three = |list: &[String], what: &str| -> anyhow::Result<PolicyFile> {
            anyhow::ensure!(list.len() == 3, "{what}: three keys expected, found {}", list.len());
            for k in list {
                key_from_text(k).with_context(|| format!("{what}: bad key"))?;
            }
            Ok(PolicyFile { threshold: 2, keys: list.to_vec(), required: Vec::new() })
        };
        let zeros = |n: usize| "0".repeat(2 * n);
        Ok(GenesisFile {
            network: network_name(network).into(),
            timestamp: 0,
            bitcoin_block_hash: zeros(32),
            // The mainnet starts at 17 bits (ADR 0160); the testnet keeps the minimum.
            initial_difficulty_bits: if network == Network::Mainnet {
                MAINNET_START_DIFFICULTY_BITS * BIT_UNIT
            } else {
                L_MIN
            },
            tables: GenesisFile::from_config_tables(&entries),
            dev_fund_policy: three(&keys.dev_fund, "dev_fund")?,
            table_council_policy: three(&keys.table_council, "table_council")?,
            allocations: Vec::new(),
            tokenomics: Some(TokenomicsParams::brief_defaults(network).into()),
            devnet_faucet: Vec::new(),
            training: Some(TrainingFile::from(&crate::train::default_training(0, |id| {
                entries.iter().any(|t| t.table_id == id)
            }))),
            founder_payout: None,
        })
    }

    /// Sets the founder's payout address (ADR 0164). It must decode for this genesis' network; `genesis check` refuses a protocol account.
    pub fn set_founder_payout(&mut self, address: &str) -> anyhow::Result<()> {
        let network = match self.network.as_str() {
            "mainnet" => Network::Mainnet,
            "testnet" => Network::Testnet,
            "devnet" => Network::Devnet,
            other => bail!("unknown network `{other}`"),
        };
        let payout = Address::decode(address, network).map_err(|e| anyhow!("{address}: {e}"))?;
        if self.allocations.iter().any(|a| Address::decode(&a.address, network).is_ok_and(|x| x == payout)) {
            bail!(
                "{address}: this address holds a testnet allocation; the founder payout address never receives one (brief F.6)"
            );
        }
        self.founder_payout = Some(address.to_string());
        Ok(())
    }

    /// Replaces the testnet-program allocations of the genesis (ADR 0147: the list `tools/testnet-ledger/allocate.py` writes). Every address must
    /// decode for this genesis' network, appear once, and hold a positive amount; the totals are checked by `genesis check`.
    pub fn set_allocations(&mut self, list: Vec<AllocationFile>) -> anyhow::Result<usize> {
        let network = match self.network.as_str() {
            "mainnet" => Network::Mainnet,
            "testnet" => Network::Testnet,
            "devnet" => Network::Devnet,
            other => bail!("unknown network `{other}`"),
        };
        let mut seen = std::collections::BTreeSet::new();
        for a in &list {
            let address = Address::decode(&a.address, network).map_err(|e| anyhow!("{}: {e}", a.address))?;
            if a.amount == 0 || !seen.insert(address) {
                bail!("{}: a zero amount or a repeated address", a.address);
            }
            if self.founder_payout.as_deref().is_some_and(|p| Address::decode(p, network).is_ok_and(|p| p == address)) {
                bail!("{}: the founder payout address never receives a testnet allocation (brief F.6)", a.address);
            }
        }
        let n = list.len();
        self.allocations = list;
        Ok(n)
    }

    /// ADR 0172 (PROPOSED): adds the training-only TESS light-curve table SPA-10 to this genesis, on `file`, the bytes of its dataset. The
    /// table has a base weight of 0 (never drawn, so the odds of the other tables do not change) and no engine, package or calibration.
    /// Its model starts from the chain's initial weights and trains on every block. The file must be the one this build pins.
    pub fn add_tess_table(&mut self, file: &[u8], hidden: u16, k: u16, lr_q16: i64) -> anyhow::Result<()> {
        use swanomaly_mined_train::chain::{TASK_VERSION_REAL, initial_model};
        use swanomaly_mined_train::real::{Dataset, TESS_TABLE, install};
        use swanomaly_primitives::params::{
            BIT_UNIT, MODEL_MAX_HIDDEN, TRAIN_CLIP_DEFAULT, TRAIN_H_DEFAULT, TRAIN_K_MAX,
        };
        anyhow::ensure!(hidden <= MODEL_MAX_HIDDEN, "at most {MODEL_MAX_HIDDEN} hidden units");
        anyhow::ensure!((1..=TRAIN_K_MAX).contains(&k) && lr_q16 > 0, "K or learning rate out of range");
        anyhow::ensure!(!self.tables.iter().any(|t| t.table_id == TESS_TABLE), "table {TESS_TABLE} is already there");
        let dataset = Dataset::parse(file).map_err(|e| anyhow!("dataset file: {e:?}"))?;
        anyhow::ensure!(dataset.table_id() == TESS_TABLE, "the file is for table {}", dataset.table_id());
        let (dim, hash, baseline_q16) = (dataset.dim(), dataset.hash(), dataset.train_rate_q16());
        install(dataset).map_err(|e| anyhow!("dataset file: {e:?}"))?;
        let training = self.training.as_mut().ok_or_else(|| anyhow!("this genesis has no training models"))?;
        let zero = "0".repeat(64);
        self.tables.push(TableFile {
            table_id: TESS_TABLE,
            version: 1,
            code: "SPA-10".into(),
            public_name: "TESS light-curve vetting".into(),
            family: "SPA".into(),
            sigil: 10,
            cost_class: "S".into(),
            base_weight: 0,
            alpha_q16: swanomaly_primitives::params::ALPHA_DEFAULT_Q16,
            cal_min: 8 * BIT_UNIT,
            cal_max: 40 * BIT_UNIT,
            work_offset: 0,
            manifest_hash: zero.clone(),
            package_hash: zero.clone(),
            calibration_commitment: zero,
        });
        training.models.push(ModelFile {
            table_id: TESS_TABLE,
            task_version: TASK_VERSION_REAL,
            dim: u16::try_from(dim)?,
            hidden,
            k,
            h: TRAIN_H_DEFAULT,
            lr_q16,
            clip: TRAIN_CLIP_DEFAULT,
            baseline_q16,
            weights: initial_model(TESS_TABLE, dim, usize::from(hidden)).weights().to_vec(),
        });
        training.real_data.push(RealDataPin { table_id: TESS_TABLE, hash: hex::encode(hash) });
        Ok(())
    }

    /// Moves models onto the real-data task (ADR 0146). Installs (and so checks the pinned hash of) the files of `dir` it needs first: those
    /// of the tables the `profile` names, or without a profile those of the genesis models that have a real-data task.
    /// Without a `profile`, every model whose table has a file moves, logistic, with the genesis defaults; with one, only the tables it
    /// names move, each with its layout, `K` and learning rate, and the others keep their simulator task. The hash of the file of every
    /// table moved is written into the genesis file (`training.real_data`). Returns the tables moved. A genesis with such a model needs
    /// `--real-data-dir` at run time.
    pub fn set_real_data(&mut self, dir: &std::path::Path, profile: Option<&RealProfile>) -> anyhow::Result<Vec<u32>> {
        let training = self.training.as_mut().ok_or_else(|| anyhow!("this genesis has no training models"))?;
        let needed: Vec<u32> = match profile {
            Some(p) => p.tables.iter().map(|t| t.table_id).collect(),
            None => training
                .models
                .iter()
                .map(|m| m.table_id)
                .filter(|id| swanomaly_mined_train::real::real_dim(*id).is_some())
                .collect(),
        };
        swanomaly_mined_train::real::install_tables(dir, &needed).map_err(|e| anyhow!("real-data files: {e}"))?;
        let mut genesis = TrainingGenesis::from(&*training);
        let moved = match profile {
            None => crate::train::use_real_data(&mut genesis),
            Some(p) => {
                let choices: Vec<crate::train::RealChoice> = p
                    .tables
                    .iter()
                    .map(|t| crate::train::RealChoice {
                        table_id: t.table_id,
                        hidden: t.hidden,
                        k: t.k,
                        lr_q16: t.lr_q16,
                    })
                    .collect();
                crate::train::use_real_data_with(&mut genesis, &choices).map_err(|e| anyhow!("profile: {e}"))?
            }
        };
        *training = TrainingFile::from(&genesis);
        training.real_data = moved
            .iter()
            .filter_map(|id| swanomaly_mined_train::real::installed(*id).map(|d| (*id, d.hash())))
            .map(|(table_id, hash)| RealDataPin { table_id, hash: hex::encode(hash) })
            .collect();
        Ok(moved)
    }

    /// What is wrong with the real-data declaration of this genesis (ADR 0146); empty when it is consistent. Every model on the real-data task
    /// needs a pin, the pin must be the hash this build pins for that table, no pin may name another table, and, when `dir` is given, the file
    /// there must have that hash. A genesis without a real-data model has nothing to check.
    #[must_use]
    pub fn real_data_problems(&self, dir: Option<&std::path::Path>) -> Vec<String> {
        use swanomaly_mined_train::chain::TASK_VERSION_REAL;
        use swanomaly_mined_train::real::{Dataset, PINNED};
        let mut problems = Vec::new();
        let Some(training) = &self.training else { return problems };
        for m in training.models.iter().filter(|m| m.task_version == TASK_VERSION_REAL) {
            let Some(build) = PINNED.iter().find(|p| p.table_id == m.table_id) else {
                problems
                    .push(format!("table {}: on the real-data task, but this build has no file for it", m.table_id));
                continue;
            };
            if usize::from(m.dim) != build.dim {
                problems
                    .push(format!("table {}: the model has {} features, the file {}", m.table_id, m.dim, build.dim));
            }
            match training.real_data.iter().find(|p| p.table_id == m.table_id) {
                None => problems
                    .push(format!("table {}: on the real-data task but the genesis declares no file hash", m.table_id)),
                Some(pin) if pin.hash != hex::encode(build.hash) => problems.push(format!(
                    "table {}: the genesis declares file {} but this build pins {}",
                    m.table_id,
                    pin.hash,
                    hex::encode(build.hash)
                )),
                Some(pin) => {
                    if let Some(dir) = dir {
                        let path = dir.join(format!("{}.rds", m.table_id));
                        match std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|b| Dataset::parse(&b).map(|d| d.hash()).map_err(|e| format!("{e:?}")))
                        {
                            Ok(hash) if hex::encode(hash) == pin.hash => {}
                            Ok(_) => {
                                problems.push(format!("{}: the file does not have the declared hash", path.display()));
                            }
                            Err(e) => problems.push(format!("{}: {e}", path.display())),
                        }
                    }
                }
            }
        }
        let placeholder = hex::encode(swanomaly_mined_train::real::PLACEHOLDER_TESS_HASH);
        if self.network == "mainnet" && training.real_data.iter().any(|p| p.hash == placeholder) {
            problems
                .push("table 8010: the pinned file is the SYNTHETIC PLACEHOLDER, never for a mainnet genesis".into());
        }
        for pin in &training.real_data {
            if !training.models.iter().any(|m| m.table_id == pin.table_id && m.task_version == TASK_VERSION_REAL) {
                problems.push(format!(
                    "table {}: a file hash is declared but the model is not on the real-data task",
                    pin.table_id
                ));
            }
        }
        problems
    }

    fn from_config_tables(entries: &[TableEntry]) -> Vec<TableFile> {
        entries
            .iter()
            .map(|t| TableFile {
                table_id: t.table_id,
                version: t.version,
                code: String::from_utf8_lossy(&t.code).into_owned(),
                public_name: t.public_name.clone(),
                family: String::from_utf8_lossy(&t.family).into_owned(),
                sigil: t.sigil,
                cost_class: CLASSES.get(usize::from(t.cost_class)).copied().unwrap_or("?").into(),
                base_weight: t.base_weight,
                alpha_q16: t.alpha_q16,
                cal_min: t.cal_min,
                cal_max: t.cal_max,
                work_offset: t.work_offset,
                manifest_hash: hex::encode(t.manifest_hash),
                package_hash: hex::encode(t.package_hash),
                calibration_commitment: hex::encode(t.calibration_commitment),
            })
            .collect()
    }
}

#[cfg(test)]
mod dataset_binding_tests {
    use super::*;
    use swanomaly_mined_train::chain::{TASK_VERSION, TASK_VERSION_REAL};

    fn model(table_id: u32, task_version: u32) -> ModelFile {
        ModelFile {
            table_id,
            task_version,
            dim: 3,
            hidden: 0,
            k: 32,
            h: 8,
            lr_q16: 32_768,
            clip: 262_144,
            baseline_q16: 6_554,
            weights: vec![0; 4],
        }
    }

    /// ADR 0149 part C: the file's declared pins become the dataset hash of the model's genesis, and a genesis gives them back.
    #[test]
    fn the_declared_pins_become_the_dataset_hash_of_the_genesis_and_back() {
        let pin = [0x5A; 32];
        let file = TrainingFile {
            start_height: 0,
            models: vec![model(9_001, TASK_VERSION_REAL), model(1_003, TASK_VERSION), model(15_001, TASK_VERSION_REAL)],
            real_data: vec![
                RealDataPin { table_id: 9_001, hash: hex::encode(pin) },
                // a pin for a model that is not on the real-data task binds nothing
                RealDataPin { table_id: 1_003, hash: hex::encode([0x11; 32]) },
            ],
        };
        let genesis = TrainingGenesis::from(&file);
        let bound: Vec<_> = genesis.models.iter().map(|m| (m.table_id, m.data_hash)).collect();
        // table 15001 is on the real-data task with no pin: nothing is bound (the trainer then refuses its steps, `genesis check` says so)
        assert_eq!(bound, vec![(9_001, Some(pin)), (1_003, None), (15_001, None)]);
        let back = TrainingFile::from(&genesis);
        assert_eq!(back.real_data, vec![RealDataPin { table_id: 9_001, hash: hex::encode(pin) }]);
    }

    /// A pin that is not 64 hex characters binds nothing.
    #[test]
    fn a_malformed_pin_binds_nothing() {
        let file = TrainingFile {
            start_height: 0,
            models: vec![model(9_001, TASK_VERSION_REAL)],
            real_data: vec![RealDataPin { table_id: 9_001, hash: "zz".into() }],
        };
        assert_eq!(TrainingGenesis::from(&file).models[0].data_hash, None);
    }
}
