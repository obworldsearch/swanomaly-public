//! The interdependent mutual-giant-component cascade and the threshold cascade.

use alloc::vec;
use alloc::vec::Vec;

use super::{FailureSet, Graph, UnionFind, giant_component};
use crate::EngineError;

/// A one-to-one dependency between layers `a` and `b`: node i of `a` and node `map[i]` of `b`
/// depend on each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// First layer.
    pub a: usize,
    /// Second layer.
    pub b: usize,
    /// Bijection from the nodes of `a` to the nodes of `b`.
    pub map: Vec<u32>,
}

/// Counts after one stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageStats {
    /// Stage index, 0-based.
    pub stage: u32,
    /// Functional nodes per layer at the end of the stage.
    pub functional: Vec<u32>,
    /// Giant-component size per layer, before the dependency step of this stage.
    pub giant: Vec<u32>,
    /// False once the cascade is at its fixed point (the stage is masked, never skipped).
    pub changed: bool,
}

/// Cascade of failures in interdependent networks (Buldyrev et al. 2010; Gao et al. 2011; INF-08
/// §2, §13; TEL-06): a node is functional only if it is in the giant component of its own layer
/// among functional nodes and its dependency partners are functional.
///
/// One stage (INF-08 §13): every layer keeps only its giant component among its functional nodes;
/// then, dependency by dependency in the given order, both partners stay functional only if both
/// are. With the star tree (1, 2), (1, 3) this is exactly the INF-08 sketch.
#[derive(Debug, Clone)]
pub struct InterdependentCascade {
    layers: Vec<Graph>,
    deps: Vec<Dependency>,
    alive: Vec<Vec<bool>>,
    stage: u32,
    converged: bool,
}

fn is_bijection(map: &[u32]) -> bool {
    let mut seen = vec![false; map.len()];
    map.iter().all(|&j| match seen.get_mut(j as usize) {
        Some(s) if !*s => {
            *s = true;
            true
        }
        _ => false,
    })
}

impl InterdependentCascade {
    /// Layers (undirected) and dependency links forming a tree over the layers.
    pub fn new(layers: Vec<Graph>, deps: Vec<Dependency>) -> Result<InterdependentCascade, EngineError> {
        if layers.is_empty() || deps.len() + 1 != layers.len() || layers.iter().any(Graph::is_directed) {
            return Err(EngineError::BadDependency);
        }
        let mut tree = UnionFind::new(u32::try_from(layers.len()).map_err(|_| EngineError::BadShape)?);
        for d in &deps {
            let (Some(ga), Some(gb)) = (layers.get(d.a), layers.get(d.b)) else {
                return Err(EngineError::BadDependency);
            };
            let n = ga.node_count() as usize;
            if d.a == d.b || gb.node_count() as usize != n || d.map.len() != n || !is_bijection(&d.map) {
                return Err(EngineError::BadDependency);
            }
            let (a, b) = (u32::try_from(d.a).unwrap_or(0), u32::try_from(d.b).unwrap_or(0));
            if tree.find(a) == tree.find(b) {
                return Err(EngineError::BadDependency);
            }
            tree.union(a, b);
        }
        let alive = layers.iter().map(|g| vec![true; g.node_count() as usize]).collect();
        Ok(InterdependentCascade { layers, deps, alive, stage: 0, converged: false })
    }

    /// Applies random initial failures to a layer (before the first stage).
    pub fn apply_failures(&mut self, layer: usize, failures: &FailureSet) -> Result<(), EngineError> {
        let alive = self.alive.get_mut(layer).ok_or(EngineError::BadShape)?;
        if failures.len() != alive.len() {
            return Err(EngineError::BadShape);
        }
        for (i, a) in alive.iter_mut().enumerate() {
            *a &= !failures.is_failed(u32::try_from(i).unwrap_or(u32::MAX));
        }
        Ok(())
    }

    /// True when node i of a layer is functional.
    #[must_use]
    pub fn is_functional(&self, layer: usize, i: u32) -> bool {
        self.alive.get(layer).and_then(|a| a.get(i as usize)).copied().unwrap_or(false)
    }

    fn functional_counts(&self) -> Vec<u32> {
        self.alive.iter().map(|a| u32::try_from(a.iter().filter(|x| **x).count()).unwrap_or(u32::MAX)).collect()
    }

    /// One stage. After the fixed point it changes nothing and reports `changed = false`.
    pub fn stage(&mut self) -> StageStats {
        let stage = self.stage;
        self.stage += 1;
        let before = self.alive.clone();
        let mut giant = Vec::with_capacity(self.layers.len());
        for (g, alive) in self.layers.iter().zip(self.alive.iter_mut()) {
            let (mask, size) = giant_component(g, alive);
            *alive = mask;
            giant.push(size);
        }
        for d in &self.deps {
            for (i, &j) in d.map.iter().enumerate() {
                let both = self.alive[d.a][i] && self.alive[d.b][j as usize];
                self.alive[d.a][i] = both;
                self.alive[d.b][j as usize] = both;
            }
        }
        let changed = !self.converged && before != self.alive;
        self.converged |= !changed;
        StageStats { stage, functional: self.functional_counts(), giant, changed }
    }
}

/// When a node fails, given its failed exposures and its exposure count (in-degree).
pub trait FailRule {
    /// True when `node` fails with `failed` of its `exposures` failed.
    fn fails(&self, node: u32, failed: u32, exposures: u32) -> bool;
}

impl<F: Fn(u32, u32, u32) -> bool> FailRule for F {
    fn fails(&self, node: u32, failed: u32, exposures: u32) -> bool {
        self(node, failed, exposures)
    }
}

/// Fails when the failed share of exposures exceeds num/den: den · failed > num · exposures
/// (FIN-04 §3: 5 · failed_i > j_i for the 0.2 threshold, Gai & Kapadia 2010, Eq. 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FractionAbove {
    /// Numerator of the threshold share.
    pub num: u32,
    /// Denominator of the threshold share.
    pub den: u32,
}

impl FailRule for FractionAbove {
    fn fails(&self, _node: u32, failed: u32, exposures: u32) -> bool {
        u64::from(self.den) * u64::from(failed) > u64::from(self.num) * u64::from(exposures)
    }
}

/// Counts after one round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundStats {
    /// Round index, 1-based (round 0 is the initial failure set).
    pub round: u32,
    /// Nodes failed in this round (0: the cascade has stopped; the round is masked).
    pub new_failures: u32,
    /// Nodes failed so far, initial failures included.
    pub total_failed: u32,
}

/// Synchronous threshold cascade on a graph whose arc u → v means "v is exposed to u" (FIN-04:
/// the failure of a debtor u counts against each creditor v). Each round propagates the failures
/// of the previous round and fails every surviving node the rule selects, in index order.
#[derive(Debug, Clone)]
pub struct ThresholdCascade<'g> {
    graph: &'g Graph,
    failed: Vec<bool>,
    hits: Vec<u32>,
    exposures: Vec<u32>,
    frontier: Vec<u32>,
    total: u32,
    round: u32,
}

impl<'g> ThresholdCascade<'g> {
    /// A cascade started by random initial failures.
    pub fn new(graph: &'g Graph, initial: &FailureSet) -> Result<ThresholdCascade<'g>, EngineError> {
        let n = graph.node_count();
        if initial.len() != n as usize {
            return Err(EngineError::BadShape);
        }
        let failed: Vec<bool> = (0..n).map(|i| initial.is_failed(i)).collect();
        let frontier: Vec<u32> = (0..n).filter(|&i| failed[i as usize]).collect();
        let total = initial.count();
        Ok(ThresholdCascade {
            graph,
            hits: vec![0; n as usize],
            exposures: graph.in_degrees(),
            failed,
            frontier,
            total,
            round: 0,
        })
    }

    /// True once node i has failed.
    #[must_use]
    pub fn is_failed(&self, i: u32) -> bool {
        self.failed.get(i as usize).copied().unwrap_or(false)
    }

    /// Exposure count (in-degree) of node i.
    #[must_use]
    pub fn exposures(&self, i: u32) -> u32 {
        self.exposures.get(i as usize).copied().unwrap_or(0)
    }

    /// One round.
    pub fn round(&mut self, rule: &impl FailRule) -> RoundStats {
        self.round += 1;
        let mut touched = Vec::new();
        for &u in &self.frontier {
            for &v in self.graph.neighbors(u) {
                self.hits[v as usize] += 1;
                if !self.failed[v as usize] {
                    touched.push(v);
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        let newly: Vec<u32> =
            touched.into_iter().filter(|&v| rule.fails(v, self.hits[v as usize], self.exposures[v as usize])).collect();
        for &v in &newly {
            self.failed[v as usize] = true;
        }
        let new_failures = u32::try_from(newly.len()).unwrap_or(u32::MAX);
        self.total += new_failures;
        self.frontier = newly;
        RoundStats { round: self.round, new_failures, total_failed: self.total }
    }
}
