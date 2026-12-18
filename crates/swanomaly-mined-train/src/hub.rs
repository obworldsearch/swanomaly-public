//! The training hub (ADR 0129): the rules of one AI table's mined training as a deterministic state machine, independent of any
//! transport. A gateway or a test drives it with the same four calls: a miner **commits** to a unit, a later beacon fixes the
//! **challenge**, the miner **opens** the challenged runs, the two members check them, and the hub **closes the round** when enough
//! certified contributions are in.
//!
//! Rules enforced here, each with its test (`hub_tests.rs`):
//! - a unit is for the **current** model version only, and a (miner, unit number) pair is used **once**: reserved at commitment, never
//!   freed, so a miner cannot recommit until he gets an easy challenge;
//! - the challenge exists only after a beacon at least `min_lag` blocks after the commitment (the miner cannot know it when committing);
//! - both members must reproduce every challenged leaf (no tolerance, [`crate::certify`]); a rejection is a strike, and a miner with
//!   `strikes_to_ban` strikes is banned from the hub;
//! - only **certified** contributions reach the model service; the round closes only with at least `min_round` of them, then clip,
//!   trimmed mean and the private validation gate apply ([`crate::intagg`]), and the round number (the model version of the next
//!   units) advances whether the update was applied or refused.
//!
//! What it does not do: it does not pay anyone. Whether a share's payment depends on a certified unit is a separate decision with its
//! own switch (ADR 0129, off by default). Not consensus; no private data.

use std::collections::{BTreeMap, BTreeSet};

use swanomaly_primitives::hash::Hash;

use crate::intagg::{IntService, Round};
use crate::intnet::Model;
use crate::task::vector_hash;
use crate::{Commitment, Member, Opening, UnitSpec, Verdict, beacon_is_late_enough, certify, challenge};

/// The fixed settings of one AI table's training.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubConfig {
    /// Table id of the AI table.
    pub table_id: u32,
    /// Runs in every unit.
    pub runs: u32,
    /// Challenged runs per unit.
    pub k: u32,
    /// Blocks between a commitment and the earliest beacon usable for its challenge.
    pub min_lag: u64,
    /// Certified contributions needed to close a round.
    pub min_round: usize,
    /// Learning rate of the round (Q16).
    pub lr: i64,
    /// Rejections after which a miner is banned.
    pub strikes_to_ban: u32,
}

/// Why the hub refuses a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The miner is banned.
    Banned,
    /// The unit is for another table.
    WrongTable,
    /// The unit is for another model version than the current one.
    WrongVersion {
        /// The version units must carry now.
        current: u32,
    },
    /// The unit does not have the configured number of runs.
    WrongRuns,
    /// This (miner, unit number) was already committed.
    UnitReused,
    /// The contribution does not fit the model, does not match its committed hash, or has an absurd entry.
    BadContribution,
    /// No commitment with this hash is waiting for its opening.
    UnknownCommitment,
    /// The beacon is not late enough after the commitment.
    BeaconTooEarly,
}

struct Pending {
    commitment: Commitment,
    contribution: Vec<i64>,
}

/// Largest absolute value of a contribution entry accepted at all (far above any honest mean gradient, which is below 2^20).
pub const CONTRIBUTION_ENTRY_LIMIT: i64 = 1 << 40;

/// The hub.
pub struct Hub {
    cfg: HubConfig,
    service: IntService,
    round: u32,
    used: BTreeSet<(Hash, u64)>,
    pending: BTreeMap<Hash, Pending>,
    pool: Vec<Vec<i64>>,
    strikes: BTreeMap<Hash, u32>,
}

impl Hub {
    /// A hub at round 0.
    #[must_use]
    pub fn new(cfg: HubConfig, service: IntService) -> Self {
        Self {
            cfg,
            service,
            round: 0,
            used: BTreeSet::new(),
            pending: BTreeMap::new(),
            pool: Vec::new(),
            strikes: BTreeMap::new(),
        }
    }

    /// A hub restarted at `round` with a restored model (the hash chain starts again from that model).
    #[must_use]
    pub fn new_at(cfg: HubConfig, service: IntService, round: u32) -> Self {
        let mut hub = Self::new(cfg, service);
        hub.round = round;
        hub
    }

    /// The round number: the model version units must carry.
    #[must_use]
    pub fn round(&self) -> u32 {
        self.round
    }

    /// The public model of the current round.
    #[must_use]
    pub fn model(&self) -> &Model {
        self.service.model()
    }

    /// The head of the model service's hash chain.
    #[must_use]
    pub fn chain_head(&self) -> Hash {
        self.service.chain_head()
    }

    /// Certified contributions waiting for the round to close.
    #[must_use]
    pub fn pooled(&self) -> usize {
        self.pool.len()
    }

    /// Validation loss of the current model (private to the service).
    #[must_use]
    pub fn loss(&self) -> u128 {
        self.service.loss()
    }

    /// Is the miner banned?
    #[must_use]
    pub fn is_banned(&self, miner: &Hash) -> bool {
        self.strikes.get(miner).is_some_and(|&s| s >= self.cfg.strikes_to_ban)
    }

    /// A miner commits to a unit with the hash of his contribution and sends the contribution. Returns the commitment hash.
    pub fn commit(&mut self, commitment: Commitment, contribution: Vec<i64>) -> Result<Hash, Refusal> {
        let spec = commitment.spec;
        if self.is_banned(&spec.miner) {
            return Err(Refusal::Banned);
        }
        if spec.table_id != self.cfg.table_id {
            return Err(Refusal::WrongTable);
        }
        if spec.model_version != self.round {
            return Err(Refusal::WrongVersion { current: self.round });
        }
        if spec.runs != self.cfg.runs {
            return Err(Refusal::WrongRuns);
        }
        if contribution.len() != self.service.model().shape().params()
            || vector_hash(&contribution) != commitment.contribution
            || contribution.iter().any(|v| v.unsigned_abs() > CONTRIBUTION_ENTRY_LIMIT.unsigned_abs())
        {
            return Err(Refusal::BadContribution);
        }
        if !self.used.insert((spec.miner, spec.unit_no)) {
            return Err(Refusal::UnitReused);
        }
        let h = commitment.hash();
        self.pending.insert(h, Pending { commitment, contribution });
        Ok(h)
    }

    /// The unit and the height of a commitment waiting for its opening.
    #[must_use]
    pub fn pending(&self, commitment_hash: &Hash) -> Option<(UnitSpec, u64)> {
        self.pending.get(commitment_hash).map(|p| (p.commitment.spec, p.commitment.height))
    }

    /// The settings of this hub.
    #[must_use]
    pub fn config(&self) -> HubConfig {
        self.cfg
    }

    /// The challenged run indices of a waiting commitment for a given beacon.
    #[must_use]
    pub fn challenge(&self, commitment_hash: &Hash, beacon: &Hash) -> Option<Vec<u32>> {
        let p = self.pending.get(commitment_hash)?;
        Some(challenge(commitment_hash, beacon, p.commitment.spec.runs, self.cfg.k))
    }

    /// The miner opens the challenged runs; the two members check them. On `Certified` the contribution joins the round's pool; on a
    /// rejection the miner takes a strike and the unit is spent; if the check could not conclude, the commitment keeps waiting.
    pub fn open(
        &mut self,
        commitment_hash: &Hash,
        beacon_height: u64,
        beacon: &Hash,
        openings: &[Opening],
        members: [&dyn Member; 2],
    ) -> Result<Verdict, Refusal> {
        let p = self.pending.remove(commitment_hash).ok_or(Refusal::UnknownCommitment)?;
        if !beacon_is_late_enough(p.commitment.height, beacon_height, self.cfg.min_lag) {
            self.pending.insert(*commitment_hash, p);
            return Err(Refusal::BeaconTooEarly);
        }
        let verdict = certify(&p.commitment, openings, beacon, self.cfg.k, members);
        match verdict {
            Verdict::Certified => self.pool.push(p.contribution),
            Verdict::Rejected(_) => {
                *self.strikes.entry(p.commitment.spec.miner).or_insert(0) += 1;
            }
            Verdict::NotCertified(_) => {
                self.pending.insert(*commitment_hash, p);
            }
        }
        Ok(verdict)
    }

    /// Closes the round if enough certified contributions are in: aggregate, validate, apply or refuse, advance the round. Waiting
    /// commitments of the old round are dropped (their units are spent). `None` if the pool is too small.
    pub fn close_round(&mut self) -> Option<Round> {
        if self.pool.len() < self.cfg.min_round {
            return None;
        }
        let result = self.service.round(&self.pool, self.cfg.lr);
        self.pool.clear();
        self.pending.clear();
        self.round += 1;
        Some(result)
    }
}
