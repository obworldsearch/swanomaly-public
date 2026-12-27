//! The one kind of job this program knows: a unit of candidate models of the integer network. Everything a candidate is follows from
//! public values (data hash, champion, identity, unit number, position), so the hub can recompute any of them.
//!
//! The hashes are the science layer's own (SHA-256 of a domain tag and length-prefixed parts): nothing here is a chain hash.

use sha2::{Digest, Sha256};
use sha3::Shake256;
use sha3::digest::{ExtendableOutput, Update, XofReader};
use swanomaly_mined_train::intagg::clip_l2;
use swanomaly_mined_train::intnet::{Model, ONE, Shape};

const SEED_TAG: &str = "swanomaly/v1/science/unit";
const CANDIDATE_TAG: &str = "swanomaly/v1/science/candidate";
const LEAF_TAG: &str = "swanomaly/v1/science/leaf";
const MODEL_TAG: &str = "swanomaly/v1/science/model";
/// Hidden layer sizes a candidate may have.
pub const HIDDEN_CHOICES: [usize; 4] = [0, 8, 16, 32];
/// Most candidates of one unit, whatever the server asks.
pub const MAX_CANDIDATES: u32 = 8_192;
/// Most training steps of one candidate, whatever the server asks.
pub const MAX_STEPS: u32 = 8_192;
/// Most records of one training step.
pub const MAX_BATCH: u32 = 16;
/// Largest records file.
pub const MAX_DATA_BYTES: usize = 32 << 20;

/// SHA-256 of `tag` and `parts`, each preceded by its length.
#[must_use]
pub fn tagged(tag: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut d = Sha256::new();
    for part in std::iter::once(tag.as_bytes()).chain(parts.iter().copied()) {
        Digest::update(&mut d, u32::try_from(part.len()).unwrap_or(u32::MAX).to_le_bytes());
        Digest::update(&mut d, part);
    }
    d.finalize().into()
}

fn weight_bytes(weights: &[i32]) -> Vec<u8> {
    weights.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The identifier of a model in the science layer.
#[must_use]
pub fn model_id(hidden: usize, weights: &[i32]) -> [u8; 32] {
    tagged(MODEL_TAG, &[&u32::try_from(hidden).unwrap_or(u32::MAX).to_le_bytes(), &weight_bytes(weights)])
}

/// A records file (`SREC`): `inputs` values then the label, as `i32`, training records first, then the records that score.
#[derive(Debug)]
pub struct Records {
    /// Number of inputs.
    pub dim: usize,
    /// Training records.
    pub n_train: usize,
    /// Scoring records.
    pub n_score: usize,
    /// The records, `dim + 1` values each.
    pub values: Vec<i32>,
    /// SHA-256 of the file.
    pub sha256: [u8; 32],
}

impl Records {
    /// Reads a records file; anything out of bounds is refused.
    ///
    /// # Errors
    /// Not a records file, a wrong length, or a shape out of bounds.
    pub fn parse(raw: &[u8]) -> Result<Records, String> {
        let bad = || "not a records file".to_owned();
        if raw.len() > MAX_DATA_BYTES || raw.len() < 24 || &raw[..4] != b"SREC" {
            return Err(bad());
        }
        let dim = u32::from_le_bytes(raw[4..8].try_into().map_err(|_| bad())?) as usize;
        let count = |at: usize| -> Result<usize, String> {
            usize::try_from(u64::from_le_bytes(raw[at..at + 8].try_into().map_err(|_| bad())?)).map_err(|_| bad())
        };
        let (n_train, n_score) = (count(8)?, count(16)?);
        if dim == 0 || dim > Model::MAX_DIM || n_train == 0 {
            return Err(bad());
        }
        let wanted = n_train.checked_add(n_score).and_then(|n| n.checked_mul((dim + 1) * 4)).ok_or_else(bad)?;
        let body = &raw[24..];
        if body.len() != wanted {
            return Err("the records file has a wrong length".to_owned());
        }
        let values = body.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect();
        Ok(Records { dim, n_train, n_score, values, sha256: Sha256::digest(raw).into() })
    }

    fn record(&self, index: usize) -> (&[i32], bool) {
        let stride = self.dim + 1;
        let row = &self.values[index * stride..(index + 1) * stride];
        (&row[..self.dim], row[self.dim] != 0)
    }
}

/// What the server gives of a unit.
#[derive(Debug, Clone)]
pub struct Unit {
    /// Unit number.
    pub unit_no: u64,
    /// Candidates.
    pub count: u32,
    /// Training steps of a candidate.
    pub steps: u32,
    /// Records per step.
    pub batch: u32,
    /// Hidden units of the champion.
    pub hidden: usize,
    /// Weights of the champion.
    pub weights: Vec<i32>,
}

impl Unit {
    /// Refuses a unit that does not fit the data or the bounds of this program.
    ///
    /// # Errors
    /// Any value out of bounds.
    pub fn check(&self, dim: usize, most: u32) -> Result<(), String> {
        if self.count == 0 || self.count > most.min(MAX_CANDIDATES) {
            return Err("the unit holds more candidates than allowed".into());
        }
        if self.steps == 0 || self.steps > MAX_STEPS || self.batch == 0 || self.batch > MAX_BATCH {
            return Err("the unit asks for steps or a batch out of bounds".into());
        }
        if !HIDDEN_CHOICES.contains(&self.hidden) || self.weights.len() != (Shape { dim, hidden: self.hidden }).params()
        {
            return Err("the unit's model does not fit the data".into());
        }
        Ok(())
    }

    /// The seed of every candidate of this unit for one identity.
    #[must_use]
    pub fn seed(&self, data: &[u8; 32], miner: &[u8; 32]) -> [u8; 32] {
        let champion = model_id(self.hidden, &self.weights);
        tagged(SEED_TAG, &[data, &champion, miner, &self.unit_no.to_le_bytes()])
    }
}

/// Weights of a new model of shape `shape`, from `seed`: zero for a logistic model, small values for a network.
fn fresh_weights(shape: Shape, seed: &[u8; 32]) -> Vec<i32> {
    let n = shape.params();
    if shape.hidden == 0 {
        return vec![0; n];
    }
    let mut x = Shake256::default();
    x.update(seed);
    let mut raw = vec![0u8; 2 * n];
    x.finalize_xof().read(&mut raw);
    raw.as_chunks::<2>().0.iter().map(|c| (i32::from(u16::from_le_bytes(*c)) - 32_768) / 4).collect()
}

/// One candidate before training.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Learning rate, Q16.
    pub lr: i64,
    /// Largest norm of an update.
    pub clip: i64,
    /// State of the record stream.
    pub state: u64,
    /// Hidden units.
    pub hidden: usize,
    /// Starting weights.
    pub weights: Vec<i32>,
}

/// Candidate `j` of a unit. Nothing in it is chosen by the machine that computes it.
#[must_use]
pub fn derive(dim: usize, unit: &Unit, seed: &[u8; 32], j: u32) -> Job {
    let d = tagged(CANDIDATE_TAG, &[seed, &j.to_le_bytes()]);
    let lr = 1i64 << (10 + d[0] % 7);
    let clip = 1i64 << (14 + d[1] % 5);
    let (hidden, weights) = if d[2].is_multiple_of(4) {
        let hidden = HIDDEN_CHOICES[usize::from(d[3]) % HIDDEN_CHOICES.len()];
        (hidden, fresh_weights(Shape { dim, hidden }, &d))
    } else {
        (unit.hidden, unit.weights.clone())
    };
    let mut state = [0u8; 8];
    state.copy_from_slice(&d[8..16]);
    Job { lr, clip, state: u64::from_le_bytes(state), hidden, weights }
}

/// A trained candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trained {
    /// Hidden units.
    pub hidden: usize,
    /// Weights after training.
    pub weights: Vec<i32>,
    /// Squared error on the scoring records.
    pub error: u64,
}

/// Trains and scores one candidate on the processor, with the chain's integer network. `keep_going` is asked every 64 steps;
/// `None` when it said no (or the job does not fit the data).
#[must_use]
pub fn train(records: &Records, job: Job, batch: u32, steps: u32, keep_going: &dyn Fn() -> bool) -> Option<Trained> {
    let shape = Shape { dim: records.dim, hidden: job.hidden };
    let mut model = Model::from_weights(shape, job.weights)?;
    let n = records.n_train as u64;
    let mut state = job.state;
    let mut sum = vec![0i64; shape.params()];
    for step in 0..steps {
        if step % 64 == 0 && !keep_going() {
            return None;
        }
        sum.fill(0);
        for _ in 0..batch {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let (x, y) = records.record(usize::try_from(z % n).unwrap_or(0));
            model.add_gradient(x, y, &mut sum);
        }
        let mean: Vec<i64> = sum.iter().map(|s| s / i64::from(batch)).collect();
        model.apply_update(&clip_l2(&mean, job.clip), job.lr);
    }
    let error = (records.n_train..records.n_train + records.n_score)
        .map(|i| {
            let (x, y) = records.record(i);
            let e = (model.predict(x) - if y { ONE } else { 0 }).unsigned_abs();
            e * e
        })
        .sum();
    Some(Trained { hidden: job.hidden, weights: model.weights().to_vec(), error })
}

fn leaf(seed: &[u8; 32], j: u32, model: &[u8; 32], error: u64) -> [u8; 32] {
    tagged(LEAF_TAG, &[seed, &j.to_le_bytes(), model, &u128::from(error).to_le_bytes()])
}

fn merkle(prefix: u8, parts: &[&[u8]]) -> [u8; 32] {
    let mut d = Sha256::new();
    Digest::update(&mut d, [prefix]);
    for p in parts {
        Digest::update(&mut d, p);
    }
    d.finalize().into()
}

/// What the program keeps of a computed unit until the hub has answered: the commitment to every candidate.
pub struct Commitment {
    models: Vec<[u8; 32]>,
    errors: Vec<u64>,
    levels: Vec<Vec<[u8; 32]>>,
    /// Position of the best candidate (lowest error, first of equals).
    pub best: u32,
    /// The best candidate itself.
    pub winner: Trained,
}

/// One candidate opened for the hub's check.
pub struct Opening {
    /// Model identifier.
    pub model: [u8; 32],
    /// Squared error.
    pub error: u64,
    /// Proof: for each level, whether the sibling is on the left, and the sibling.
    pub proof: Vec<(bool, [u8; 32])>,
}

impl Commitment {
    /// Commits to the trained candidates of a unit, in order. `None` without any.
    #[must_use]
    pub fn new(seed: &[u8; 32], trained: Vec<Trained>) -> Option<Commitment> {
        let models: Vec<[u8; 32]> = trained.iter().map(|t| model_id(t.hidden, &t.weights)).collect();
        let errors: Vec<u64> = trained.iter().map(|t| t.error).collect();
        let leaves: Vec<[u8; 32]> =
            (0u32..).zip(models.iter().zip(&errors)).map(|(j, (m, &e))| merkle(0, &[&leaf(seed, j, m, e)])).collect();
        let best = errors.iter().enumerate().min_by_key(|&(j, &e)| (e, j)).map(|(j, _)| j)?;
        let mut levels = vec![leaves];
        while levels.last().is_some_and(|l| l.len() > 1) {
            let level = levels.last()?;
            let next = level.chunks(2).map(|p| if p.len() == 2 { merkle(1, &[&p[0], &p[1]]) } else { p[0] }).collect();
            levels.push(next);
        }
        let winner = trained.into_iter().nth(best)?;
        Some(Commitment { models, errors, levels, best: u32::try_from(best).ok()?, winner })
    }

    /// The root sent with the result.
    #[must_use]
    pub fn root(&self) -> [u8; 32] {
        self.levels.last().and_then(|l| l.first()).copied().unwrap_or_default()
    }

    /// Candidate `j` with its proof; `None` if the unit holds no such candidate.
    #[must_use]
    pub fn open(&self, j: u32) -> Option<Opening> {
        let mut index = usize::try_from(j).ok()?;
        let model = *self.models.get(index)?;
        let error = self.errors[index];
        let mut proof = Vec::new();
        for level in &self.levels[..self.levels.len() - 1] {
            let sibling = index ^ 1;
            if sibling < level.len() {
                proof.push((sibling < index, level[sibling]));
            }
            index /= 2;
        }
        Some(Opening { model, error, proof })
    }
}
