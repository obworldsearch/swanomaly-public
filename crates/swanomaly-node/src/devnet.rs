//! Local devnet (§19.1): deterministic keys, the devnet genesis and a block producer that plays the miner.
//!
//! Every devnet node derives the same keys and the same genesis, so devnet nodes can peer with each other. Nothing here is secret
//! and nothing here may be used outside the devnet: the founder keys, the faucet and the producer key are all derived from
//! published labels.
//!
//! Since ADR 0139 there is no committee and no sealing key: the producer runs the same reference simulators every node replays,
//! searches nonces in parallel until one attempt both reaches the rarity threshold and meets the hash target, and puts the nonce
//! in the clear in the header. Every node then replays that attempt to accept the block.

use std::sync::atomic::{AtomicBool, Ordering};

use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::block::{Block, BlockBody, ShareLeaf};
use swanomaly_primitives::catalog::CATALOG;
use swanomaly_primitives::hash::{Hash, tagged_hash};
use swanomaly_primitives::params::{BIT_UNIT, CYGNETS_PER_SWNM, L_MIN};
use swanomaly_primitives::state::TokenomicsParams;
use swanomaly_primitives::transaction::MultisigPolicy;
use swanomaly_primitives::{Address, Network};
use swanomaly_state::genesis::GenesisConfig;
use swanomaly_state::replay::AttemptReplay;
use swanomaly_state::transition::Assembled;

/// Seed of the devnet's pseudo-random choices in tools and tests (published, not secret).
pub const DEVNET_SEED: u64 = 0x5357_414E_4F4D_414C;
/// Devnet genesis time: 2026-11-21T00:00:00Z.
pub const DEVNET_GENESIS_TIME: u64 = 1_795_219_200;
/// The tables registered, and active, on the devnet: ATM-11 and the launch tables that have a reference simulator in this build (SPA-06 has none: it learns from a data file).
/// The other catalogue rows stay out of the devnet registry (ADR 0112 §2: kept, not active), so the registry the explorer and the
/// website show lists only tables that can actually be drawn and mined.
pub const DEVNET_TABLES: [&str; 6] = ["ATM-11", "ATM-03", "ATM-04", "SWX-01", "FIN-01", "PHY-12"];
/// Devnet calibration range given to every table until real calibrations exist (G2).
pub const DEVNET_CAL_BITS: (i64, i64) = (8, 40);

/// Deterministic devnet keys.
pub struct DevnetKeys {
    /// The founder's three keys (2-of-3 policies).
    pub founders: Vec<KeyPair>,
    /// A funded account for experiments (2,000 SWNM, liquid devnet faucet, ADR 0087).
    pub faucet: KeyPair,
    /// The producer's payout key.
    pub miner: KeyPair,
}

fn derived_key(label: &str, i: u8) -> KeyPair {
    KeyPair::from_secret(&tagged_hash("swanomaly/devnet/key", &[label.as_bytes(), &[i]].concat()))
}

impl DevnetKeys {
    /// Keys derived from the devnet labels.
    pub fn derive() -> anyhow::Result<DevnetKeys> {
        Ok(DevnetKeys {
            founders: (0..3).map(|i| derived_key("founder", i)).collect(),
            faucet: derived_key("faucet", 0),
            miner: derived_key("miner", 0),
        })
    }

    fn founder_policy(&self) -> MultisigPolicy {
        MultisigPolicy::ed25519(2, &self.founders.iter().map(KeyPair::public_key).collect::<Vec<_>>(), vec![])
    }

    /// The devnet genesis configuration with the whole catalogue active: what the differential and fuzz tests run on.
    pub fn genesis_config(&self) -> anyhow::Result<GenesisConfig> {
        let (lo, hi) = DEVNET_CAL_BITS;
        let tables = CATALOG
            .iter()
            .map(|r| r.genesis_entry(lo * BIT_UNIT, hi * BIT_UNIT))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| anyhow::anyhow!("catalog: {e}"))?;
        let training = crate::train::default_training(0, |id| tables.iter().any(|t| t.table_id == id));
        Ok(GenesisConfig {
            network: Network::Devnet,
            timestamp: DEVNET_GENESIS_TIME,
            bitcoin_block_hash: tagged_hash("swanomaly/devnet/bitcoin", b"no bitcoin anchor on devnet"),
            initial_difficulty_bits: L_MIN,
            tables,
            dev_fund_policy: self.founder_policy(),
            table_council_policy: self.founder_policy(),
            allocations: Vec::new(),
            tokenomics: TokenomicsParams::brief_defaults(Network::Devnet),
            devnet_faucet: vec![(self.faucet.address(), 2_000 * CYGNETS_PER_SWNM)],
            training,
            founder_payout: None,
        })
    }

    /// The genesis a running devnet starts from: [`DEVNET_TABLES`] only, as ADR 0112 §2 and §3 say (the other rows are kept, not active).
    /// Every table has the same base weight (ADR 0135): no cost-class difference and no family multiplier.
    pub fn launch_genesis_config(&self) -> anyhow::Result<GenesisConfig> {
        let mut config = self.genesis_config()?;
        config.tables.retain(|t| DEVNET_TABLES.iter().any(|c| c.as_bytes() == t.code.as_slice()));
        for t in &mut config.tables {
            t.base_weight = swanomaly_state::genesis::LAUNCH_BASE_WEIGHT;
        }
        let kept: Vec<u32> = config.tables.iter().map(|t| t.table_id).collect();
        config.training.models.retain(|m| kept.contains(&m.table_id));
        Ok(config)
    }

    /// The producer's payout address.
    #[must_use]
    pub fn miner_address(&self) -> Address {
        self.miner.address()
    }

    /// Mines an assembled template: parallel attempts, replayed with `replay`, until one reaches the rarity threshold and meets the
    /// hash target. The winning nonce goes in the header in the clear.
    pub fn mine(
        &self,
        assembled: &Assembled,
        shares: Vec<ShareLeaf>,
        replay: &dyn AttemptReplay,
    ) -> anyhow::Result<Block> {
        let template = &assembled.template;
        let template_hash: Hash = template.hash().map_err(|e| anyhow::anyhow!("{e}"))?;
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let found = AtomicBool::new(false);
        let winner = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|worker| {
                    let (found, template_hash) = (&found, &template_hash);
                    scope.spawn(move || -> anyhow::Result<Option<([u8; 32], Hash)>> {
                        let mut counter = 0u64;
                        while !found.load(Ordering::Relaxed) {
                            // A fresh nonce per attempt, distinct between workers and between mined blocks.
                            let nonce = tagged_hash(
                                "swanomaly/devnet/nonce",
                                &[&template_hash[..], &(worker as u64).to_le_bytes(), &counter.to_le_bytes()].concat(),
                            );
                            counter += 1;
                            let seed = attempt_seed(template_hash, &nonce);
                            let r = replay
                                .replay(template.table_id, template.table_version, &seed, template.rarity_bits)
                                .map_err(|e| anyhow::anyhow!("replay: {e}"))?;
                            if r.wins_block
                                && ticket_wins_block(
                                    &ticket(&r.trace_digest, template_hash),
                                    template.difficulty_bits,
                                    template.rarity_bits,
                                )
                            {
                                found.store(true, Ordering::Relaxed);
                                return Ok(Some((nonce, r.trace_digest)));
                            }
                        }
                        Ok(None)
                    })
                })
                .collect();
            let mut winner = None;
            for h in handles {
                match h.join() {
                    Ok(Ok(Some(w))) => winner = winner.or(Some(w)),
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => return Err(e),
                    Err(_) => return Err(anyhow::anyhow!("a mining thread panicked")),
                }
            }
            winner.ok_or_else(|| anyhow::anyhow!("no winning attempt"))
        })?;
        let (nonce, digest) = winner;
        let header = template.clone().into_header(digest, nonce);
        Ok(Block {
            header,
            body: BlockBody { transactions: assembled.executed.transactions.clone(), share_payouts: shares },
        })
    }
}
