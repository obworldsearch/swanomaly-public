//! Load-redistribution cascade of Motter & Lai (2002), TEL-01 §2, **random breakdown only** (TS2).
//!
//! Load L_j = number of shortest paths through node j when one unit is exchanged between every
//! ordered pair of nodes (betweenness, Brandes' accumulation); capacity C_j = (1 + α) L_j(0); after
//! the trigger (one uniformly random node), loads are recomputed on the remaining graph and every
//! node with L_j > C_j is removed, round after round, until no node is overloaded.
//!
//! Fixed point: loads in Q32.32 (`i64`), shortest-path counts σ in `u128` saturating at 2^90, the
//! ratio σ_v / σ_w floored to Q0.32; accumulation in reverse BFS order and adjacency order, so the
//! floors are reproducible. Loads and capacities are private: the engine exposes counts only, so
//! it cannot be used to rank nodes for a targeted removal.

use alloc::vec;
use alloc::vec::Vec;

use swanomaly_fixmath::Fx64;

use super::{Graph, giant_component, reachable_pairs};
use crate::EngineError;
use crate::uniform::{UniformSource, index_from_word};

const SIGMA_CAP: u128 = 1 << 90;
const ONE: i64 = 1 << 32;

/// Reusable buffers of one Brandes pass.
struct Brandes {
    dist: Vec<i32>,
    sigma: Vec<u128>,
    delta: Vec<i64>,
    order: Vec<u32>,
}

impl Brandes {
    fn new(n: usize) -> Brandes {
        Brandes { dist: vec![-1; n], sigma: vec![0; n], delta: vec![0; n], order: Vec::with_capacity(n) }
    }

    /// BFS from s over alive nodes; fills `order`, `dist`, `sigma`.
    fn bfs(&mut self, graph: &Graph, alive: &[bool], s: u32) {
        self.order.clear();
        self.dist[s as usize] = 0;
        self.sigma[s as usize] = 1;
        self.order.push(s);
        let mut head = 0;
        while let Some(&v) = self.order.get(head) {
            head += 1;
            let (dv, sv) = (self.dist[v as usize], self.sigma[v as usize]);
            for &w in graph.neighbors(v) {
                if !alive[w as usize] {
                    continue;
                }
                if self.dist[w as usize] < 0 {
                    self.dist[w as usize] = dv + 1;
                    self.order.push(w);
                }
                if self.dist[w as usize] == dv + 1 {
                    self.sigma[w as usize] = self.sigma[w as usize].saturating_add(sv).min(SIGMA_CAP);
                }
            }
        }
    }

    /// Dependency accumulation δ_v += (σ_v / σ_w)(1 + δ_w) into `load`, then resets the buffers.
    fn accumulate(&mut self, graph: &Graph, alive: &[bool], s: u32, endpoints: bool, load: &mut [i64]) {
        for idx in (0..self.order.len()).rev() {
            let w = self.order[idx];
            let (dw, sw, delta_w) = (self.dist[w as usize], self.sigma[w as usize], self.delta[w as usize]);
            let carry = u128::try_from(ONE.saturating_add(delta_w)).unwrap_or(0);
            for &v in graph.neighbors(w) {
                if alive[v as usize] && self.dist[v as usize] == dw - 1 {
                    let coef = (self.sigma[v as usize] << 32) / sw.max(1);
                    let add = i64::try_from((coef * carry) >> 32).unwrap_or(i64::MAX);
                    self.delta[v as usize] = self.delta[v as usize].saturating_add(add);
                }
            }
            if w != s {
                load[w as usize] = load[w as usize].saturating_add(delta_w);
                if endpoints {
                    load[w as usize] = load[w as usize].saturating_add(ONE);
                }
            }
        }
        if endpoints {
            let reached = i64::try_from(self.order.len()).unwrap_or(1) - 1;
            load[s as usize] = load[s as usize].saturating_add(reached.saturating_mul(ONE));
        }
        for &v in &self.order {
            self.dist[v as usize] = -1;
            self.sigma[v as usize] = 0;
            self.delta[v as usize] = 0;
        }
    }
}

/// Betweenness of every alive node over ordered pairs of alive nodes, Q32.32 raw; with
/// `endpoints` each node also counts the paths it starts or ends.
fn loads(graph: &Graph, alive: &[bool], endpoints: bool) -> Vec<i64> {
    let n = graph.node_count();
    let mut load = vec![0i64; n as usize];
    let mut b = Brandes::new(n as usize);
    for s in (0..n).filter(|&s| alive[s as usize]) {
        b.bfs(graph, alive, s);
        b.accumulate(graph, alive, s, endpoints, &mut load);
    }
    load
}

/// Counts after one round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotterLaiRound {
    /// Round index, 1-based.
    pub round: u32,
    /// Nodes removed for overload in this round (0: stable; the round is masked).
    pub removed_now: u32,
    /// Nodes still present.
    pub alive: u32,
    /// Ordered node pairs still joined by a path.
    pub reachable_pairs: u64,
}

/// The Motter–Lai cascade on an undirected graph.
#[derive(Debug, Clone)]
pub struct MotterLai<'g> {
    graph: &'g Graph,
    alive: Vec<bool>,
    capacity: Vec<i64>,
    endpoints: bool,
    round: u32,
    triggered: bool,
}

impl<'g> MotterLai<'g> {
    /// Computes the initial loads L(0) and capacities (1 + α) L(0) (α ≥ 0, from the table's
    /// TDD); `endpoints` selects whether a path counts at its two ends.
    pub fn new(graph: &'g Graph, alpha: Fx64, endpoints: bool) -> Result<MotterLai<'g>, EngineError> {
        if graph.is_directed() {
            return Err(EngineError::BadShape);
        }
        if alpha < Fx64::ZERO {
            return Err(EngineError::BadParameter);
        }
        let alive = vec![true; graph.node_count() as usize];
        let capacity = loads(graph, &alive, endpoints)
            .into_iter()
            .map(|l| l.saturating_add(Fx64::from_raw(l).mul(alpha).raw()))
            .collect();
        Ok(MotterLai { graph, alive, capacity, endpoints, round: 0, triggered: false })
    }

    /// Random breakdown: removes one node chosen uniformly at random (one word), the only trigger
    /// the engine offers. Returns the removed node; a second trigger is refused.
    pub fn trigger_random<S: UniformSource + ?Sized>(&mut self, src: &mut S) -> Result<u32, EngineError> {
        let n = self.graph.node_count();
        if self.triggered || n == 0 {
            return Err(EngineError::BadParameter);
        }
        let v = index_from_word(src.next_word(), n);
        self.alive[v as usize] = false;
        self.triggered = true;
        Ok(v)
    }

    /// One round: recompute loads on the remaining graph and remove every overloaded node.
    pub fn round(&mut self) -> MotterLaiRound {
        self.round += 1;
        let load = loads(self.graph, &self.alive, self.endpoints);
        let mut removed_now = 0u32;
        for (v, a) in self.alive.iter_mut().enumerate() {
            if *a && load[v] > self.capacity[v] {
                *a = false;
                removed_now += 1;
            }
        }
        MotterLaiRound {
            round: self.round,
            removed_now,
            alive: self.alive_count(),
            reachable_pairs: reachable_pairs(self.graph, &self.alive),
        }
    }

    /// Nodes still present.
    #[must_use]
    pub fn alive_count(&self) -> u32 {
        u32::try_from(self.alive.iter().filter(|a| **a).count()).unwrap_or(u32::MAX)
    }

    /// True when node v is still present.
    #[must_use]
    pub fn is_alive(&self, v: u32) -> bool {
        self.alive.get(v as usize).copied().unwrap_or(false)
    }

    /// Ordered pairs still joined by a path.
    #[must_use]
    pub fn reachable_pairs(&self) -> u64 {
        reachable_pairs(self.graph, &self.alive)
    }

    /// Size of the largest component of the remaining graph (the paper's N′).
    #[must_use]
    pub fn largest_component(&self) -> u32 {
        giant_component(self.graph, &self.alive).1
    }
}

#[cfg(test)]
pub(super) fn loads_for_test(graph: &Graph, alive: &[bool], endpoints: bool) -> Vec<i64> {
    loads(graph, alive, endpoints)
}
