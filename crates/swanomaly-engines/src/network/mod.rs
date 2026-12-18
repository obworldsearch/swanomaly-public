//! Network cascade engine: graphs, random graph generators, union-find and three cascades.
//!
//! - [`Graph`]: compressed adjacency (CSR) built from an edge list in a fixed order.
//! - Generators: Erdős–Rényi G(n, p) by geometric skipping (Batagelj & Brandes 2005; FIN-04 §3,
//!   one word per link), G(n, M) by rejection (INF-08 §3, N k / 2 edges), the erased
//!   configuration model for a given degree sequence (TEL-01 §2), and random permutations for
//!   one-to-one dependency links (INF-08 §3).
//! - [`UnionFind`] with path halving and union by size (INF-08 §8; GEO-01, GEO-07, URB-05).
//! - [`cascade::InterdependentCascade`]: the mutual-giant-component cascade of interdependent
//!   networks (Buldyrev et al. 2010; Gao et al. 2011), INF-08 and TEL-06.
//! - [`cascade::ThresholdCascade`]: synchronous threshold cascade with frontier propagation
//!   (FIN-04, Gai & Kapadia 2010; FIN-03 option A).
//! - [`motter_lai::MotterLai`]: the load-redistribution cascade of Motter & Lai (2002), TEL-01.
//!
//! **Safety (TS2, S6): random removal only.** Initial failures exist only as a [`FailureSet`],
//! whose constructors draw them uniformly at random (independent Bernoulli per node, or one
//! uniformly random node). No API removes nodes by degree, load, centrality or any ranking, and
//! node loads are never exposed.
//!
//! Integers only (counts, indices); the only fixed-point values are probabilities and the
//! Motter–Lai loads, kept private. Ties go to the lowest index.

use alloc::vec;
use alloc::vec::Vec;

use swanomaly_fixmath::{Fx64, trans};

use crate::EngineError;
use crate::uniform::{UniformSource, bernoulli, index_from_word, unit_open_closed};

pub mod cascade;
pub mod motter_lai;

/// A graph in compressed adjacency form. Undirected graphs store each edge in both lists;
/// directed graphs store u → v in the list of u. Neighbour order is the edge-list order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    offsets: Vec<u32>,
    targets: Vec<u32>,
    directed: bool,
}

impl Graph {
    /// A graph on `n` nodes from an edge list (endpoints below n; self-loops are refused).
    pub fn from_edges(n: u32, edges: &[(u32, u32)], directed: bool) -> Result<Graph, EngineError> {
        if edges.iter().any(|&(a, b)| a >= n || b >= n || a == b) {
            return Err(EngineError::BadShape);
        }
        let nu = n as usize;
        let mut degree = vec![0u32; nu + 1];
        for &(a, b) in edges {
            degree[a as usize] += 1;
            if !directed {
                degree[b as usize] += 1;
            }
        }
        let mut offsets = vec![0u32; nu + 1];
        for v in 0..nu {
            offsets[v + 1] = offsets[v] + degree[v];
        }
        let mut fill: Vec<u32> = offsets.clone();
        let mut targets = vec![0u32; offsets[nu] as usize];
        let mut put = |from: u32, to: u32| {
            let slot = &mut fill[from as usize];
            targets[*slot as usize] = to;
            *slot += 1;
        };
        for &(a, b) in edges {
            put(a, b);
            if !directed {
                put(b, a);
            }
        }
        Ok(Graph { offsets, targets, directed })
    }

    /// Number of nodes.
    #[must_use]
    pub fn node_count(&self) -> u32 {
        u32::try_from(self.offsets.len() - 1).unwrap_or(u32::MAX)
    }

    /// Stored arcs (twice the edges of an undirected graph).
    #[must_use]
    pub fn arc_count(&self) -> usize {
        self.targets.len()
    }

    /// True for a directed graph.
    #[must_use]
    pub fn is_directed(&self) -> bool {
        self.directed
    }

    /// Out-neighbours of v (all neighbours if undirected).
    #[must_use]
    pub fn neighbors(&self, v: u32) -> &[u32] {
        let (a, b) = (self.offsets[v as usize] as usize, self.offsets[v as usize + 1] as usize);
        &self.targets[a..b]
    }

    /// In-degree of every node (= degree if undirected).
    #[must_use]
    pub fn in_degrees(&self) -> Vec<u32> {
        let mut d = vec![0u32; self.offsets.len() - 1];
        for &t in &self.targets {
            d[t as usize] += 1;
        }
        d
    }
}

/// floor(ln u / ln(1 − p)) for one word: the number of non-links skipped before the next link.
fn geometric_skip<S: UniformSource + ?Sized>(ln_q: Fx64, src: &mut S) -> u64 {
    let ln_u = trans::ln(unit_open_closed(src.next_word()));
    // Both are ≤ 0; the raw quotient is the integer ratio.
    u64::try_from(ln_u.raw() / ln_q.raw().min(-1)).unwrap_or(u64::MAX)
}

/// Undirected G(n, p) by geometric skipping over the pairs (v, w), w < v, in the order of
/// Batagelj & Brandes (2005): one word per link plus one. p ≤ 0 gives no edge, p ≥ 1 all pairs.
pub fn gnp_undirected<S: UniformSource + ?Sized>(n: u32, p: Fx64, src: &mut S) -> Vec<(u32, u32)> {
    let mut edges = Vec::new();
    if p <= Fx64::ZERO || n < 2 {
        return edges;
    }
    if p >= Fx64::ONE {
        for v in 1..n {
            edges.extend((0..v).map(|w| (v, w)));
        }
        return edges;
    }
    let ln_q = trans::ln(Fx64::ONE.sub(p));
    let (mut v, mut w) = (1u64, 0u64);
    let mut first = true;
    let n64 = u64::from(n);
    while v < n64 {
        let skip = geometric_skip(ln_q, src);
        w = if first { skip } else { w.saturating_add(1).saturating_add(skip) };
        first = false;
        while w >= v && v < n64 {
            w -= v;
            v += 1;
        }
        if v < n64 {
            edges.push((u32::try_from(v).unwrap_or(0), u32::try_from(w).unwrap_or(0)));
        }
    }
    edges
}

/// Directed G(n, p) by geometric skipping over the n(n − 1) ordered pairs in row-major order
/// (source, then target), one word per link plus one (FIN-04 §3).
pub fn gnp_directed<S: UniformSource + ?Sized>(n: u32, p: Fx64, src: &mut S) -> Vec<(u32, u32)> {
    let mut edges = Vec::new();
    if p <= Fx64::ZERO || n < 2 {
        return edges;
    }
    let n64 = u64::from(n);
    let total = n64 * (n64 - 1);
    let push = |edges: &mut Vec<(u32, u32)>, idx: u64| {
        let (i, jj) = (idx / (n64 - 1), idx % (n64 - 1));
        let j = if jj >= i { jj + 1 } else { jj };
        edges.push((u32::try_from(i).unwrap_or(0), u32::try_from(j).unwrap_or(0)));
    };
    if p >= Fx64::ONE {
        for idx in 0..total {
            push(&mut edges, idx);
        }
        return edges;
    }
    let ln_q = trans::ln(Fx64::ONE.sub(p));
    let mut idx = geometric_skip(ln_q, src);
    while idx < total {
        push(&mut edges, idx);
        idx = idx.saturating_add(1).saturating_add(geometric_skip(ln_q, src));
    }
    edges
}

/// Undirected G(n, M): M distinct edges drawn as uniform pairs (two words each), self-loops and
/// repeated pairs rejected. Refuses M above n(n − 1)/2 or above n(n − 1)/4 (where rejection would
/// dominate), and gives up after 64 M + 1,024 draws.
pub fn gnm_undirected<S: UniformSource + ?Sized>(n: u32, m: u32, src: &mut S) -> Result<Vec<(u32, u32)>, EngineError> {
    let pairs = u64::from(n) * u64::from(n.saturating_sub(1)) / 2;
    if u64::from(m) > pairs / 2 && m > 0 {
        return Err(EngineError::BadParameter);
    }
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    let mut edges = Vec::with_capacity(m as usize);
    let mut budget = 64 * u64::from(m) + 1_024;
    while edges.len() < m as usize {
        budget = budget.checked_sub(1).ok_or(EngineError::BadParameter)?;
        let a = index_from_word(src.next_word(), n);
        let b = index_from_word(src.next_word(), n);
        if a == b || adj[a as usize].contains(&b) {
            continue;
        }
        adj[a as usize].push(b);
        adj[b as usize].push(a);
        edges.push((a, b));
    }
    Ok(edges)
}

/// Erased configuration model: stubs shuffled by Fisher–Yates (one word per position, from the
/// end), paired consecutively; self-loops, repeated pairs and an odd last stub are erased and
/// counted (TEL-01 row 10 leaves the exact rejection rule to the signed TDD; a table can redraw
/// when the count is not zero).
pub fn erased_configuration<S: UniformSource + ?Sized>(degrees: &[u32], src: &mut S) -> (Vec<(u32, u32)>, u32) {
    let mut stubs: Vec<u32> = Vec::new();
    for (v, &d) in degrees.iter().enumerate() {
        let v = u32::try_from(v).unwrap_or(u32::MAX);
        stubs.extend(core::iter::repeat_n(v, d as usize));
    }
    shuffle(&mut stubs, src);
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); degrees.len()];
    let mut edges = Vec::new();
    let mut erased = u32::try_from(stubs.len() % 2).unwrap_or(0);
    for &[a, b] in stubs.as_chunks::<2>().0 {
        if a == b || adj[a as usize].contains(&b) {
            erased += 2;
            continue;
        }
        adj[a as usize].push(b);
        adj[b as usize].push(a);
        edges.push((a, b));
    }
    (edges, erased)
}

/// Fisher–Yates shuffle from the last position down, index_from_word(w, i + 1) at position i.
pub fn shuffle<T, S: UniformSource + ?Sized>(items: &mut [T], src: &mut S) {
    for i in (1..items.len()).rev() {
        let j = index_from_word(src.next_word(), u32::try_from(i + 1).unwrap_or(u32::MAX));
        items.swap(i, j as usize);
    }
}

/// A uniformly random permutation of 0 … n − 1 (n − 1 words), for one-to-one dependency links.
pub fn random_permutation<S: UniformSource + ?Sized>(n: u32, src: &mut S) -> Vec<u32> {
    let mut p: Vec<u32> = (0..n).collect();
    shuffle(&mut p, src);
    p
}

/// Disjoint sets with path halving and union by size (the larger root wins; at equal sizes the
/// lower root index).
#[derive(Debug, Clone)]
pub struct UnionFind {
    parent: Vec<u32>,
    size: Vec<u32>,
}

impl UnionFind {
    /// n singletons.
    #[must_use]
    pub fn new(n: u32) -> UnionFind {
        UnionFind { parent: (0..n).collect(), size: vec![1; n as usize] }
    }

    /// Root of x.
    pub fn find(&mut self, mut x: u32) -> u32 {
        while self.parent[x as usize] != x {
            let grand = self.parent[self.parent[x as usize] as usize];
            self.parent[x as usize] = grand;
            x = grand;
        }
        x
    }

    /// Joins the sets of a and b.
    pub fn union(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        let (sa, sb) = (self.size[ra as usize], self.size[rb as usize]);
        let (root, child) = if sa > sb || (sa == sb && ra < rb) { (ra, rb) } else { (rb, ra) };
        self.parent[child as usize] = root;
        self.size[root as usize] = sa + sb;
    }

    /// Size of the set of x.
    pub fn size_of(&mut self, x: u32) -> u32 {
        let r = self.find(x);
        self.size[r as usize]
    }
}

/// Components of the subgraph induced by the alive nodes (edges in node order).
fn alive_components(graph: &Graph, alive: &[bool]) -> UnionFind {
    let mut uf = UnionFind::new(graph.node_count());
    for v in 0..graph.node_count() {
        if !alive[v as usize] {
            continue;
        }
        for &w in graph.neighbors(v) {
            if alive[w as usize] {
                uf.union(v, w);
            }
        }
    }
    uf
}

/// Mask of the giant component among the alive nodes, and its size. Ties between equal largest
/// components go to the one holding the lowest node index; no alive node gives size 0.
#[must_use]
pub fn giant_component(graph: &Graph, alive: &[bool]) -> (Vec<bool>, u32) {
    let mut uf = alive_components(graph, alive);
    let mut best: Option<(u32, u32)> = None;
    for v in 0..graph.node_count() {
        if alive[v as usize] {
            let (root, size) = (uf.find(v), uf.size_of(v));
            if best.is_none_or(|(_, s)| size > s) {
                best = Some((root, size));
            }
        }
    }
    let Some((root, size)) = best else {
        return (vec![false; alive.len()], 0);
    };
    let mask = (0..graph.node_count()).map(|v| alive[v as usize] && uf.find(v) == root).collect();
    (mask, size)
}

/// Number of ordered pairs (s, t), s ≠ t, of alive nodes joined by a path: Σ c (c − 1) over
/// components.
#[must_use]
pub fn reachable_pairs(graph: &Graph, alive: &[bool]) -> u64 {
    let mut uf = alive_components(graph, alive);
    let mut total = 0u64;
    for v in 0..graph.node_count() {
        if alive[v as usize] && uf.find(v) == v {
            let c = u64::from(uf.size_of(v));
            total += c * (c - 1);
        }
    }
    total
}

/// Initial failures, drawn uniformly at random only (safety items TS2 and S6). There is no
/// constructor from a list of nodes, so no cascade can start from a targeted set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureSet {
    failed: Vec<bool>,
}

impl FailureSet {
    /// No initial failure.
    #[must_use]
    pub fn none(n: u32) -> FailureSet {
        FailureSet { failed: vec![false; n as usize] }
    }

    /// Each node fails independently with probability `q` (one word per node in index order; node
    /// i fails when u_i < q). INF-08 §3 keeps node i when u_i ≥ 1 − p: the same draw with q = 1 − p.
    pub fn bernoulli<S: UniformSource + ?Sized>(n: u32, q: Fx64, src: &mut S) -> FailureSet {
        FailureSet { failed: (0..n).map(|_| bernoulli(src, q)).collect() }
    }

    /// One node chosen uniformly at random (one word, index_from_word), as the shocked bank of
    /// FIN-04 or the trigger of TEL-01. `n = 0` gives an empty set.
    pub fn single_uniform<S: UniformSource + ?Sized>(n: u32, src: &mut S) -> FailureSet {
        let mut set = FailureSet::none(n);
        if n > 0 {
            let i = index_from_word(src.next_word(), n);
            set.failed[i as usize] = true;
        }
        set
    }

    /// Node count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.failed.len()
    }

    /// True for a set over zero nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.failed.is_empty()
    }

    /// True when node i fails.
    #[must_use]
    pub fn is_failed(&self, i: u32) -> bool {
        self.failed.get(i as usize).copied().unwrap_or(false)
    }

    /// Number of failed nodes.
    #[must_use]
    pub fn count(&self) -> u32 {
        u32::try_from(self.failed.iter().filter(|f| **f).count()).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests;
