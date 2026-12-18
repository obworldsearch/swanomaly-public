use super::cascade::{Dependency, FractionAbove, InterdependentCascade, ThresholdCascade};
use super::motter_lai::{MotterLai, loads_for_test};
use super::*;
use crate::trace::{CheckpointWriter, trace_digest};
use proptest::prelude::*;
use swanomaly_fixmath::trans;
use swanomaly_prng::Prng;

fn er(n: u32, m: u32, seed: u8, stream: u64) -> Graph {
    let edges = gnm_undirected(n, m, &mut Prng::substream(&[seed; 32], stream)).unwrap();
    Graph::from_edges(n, &edges, false).unwrap()
}

/// Gao et al. (2011), Eq. 7, for a tree of n Erdős–Rényi layers of mean degree k with one-to-one
/// dependencies: P∞ = p [1 − exp(−k P∞)]^n, the largest root, by fixed-point iteration from p
/// (n = 1 is the single-network percolation of Cohen et al. 2000 on Erdős–Rényi graphs).
fn gao_p_inf(p: Fx64, k: i32, n: u32) -> Fx64 {
    let mut x = p;
    for _ in 0..2_000 {
        let g = Fx64::ONE.sub(trans::exp(x.mul_int(i64::from(k)).neg()));
        let mut v = p;
        for _ in 0..n {
            v = v.mul(g);
        }
        x = v;
    }
    x
}

/// Mutual giant share after the cascade, initial failures with probability 1 − p on layer 0.
fn mutual_giant_share(layers: u32, p: Fx64, seed: u8) -> Fx64 {
    let n = 8_192u32;
    let graphs: Vec<Graph> = (0..layers).map(|l| er(n, 2 * n, seed, u64::from(l) + 1)).collect();
    let deps = (1..layers as usize)
        .map(|l| Dependency {
            a: 0,
            b: l,
            map: random_permutation(n, &mut Prng::substream(&[seed; 32], 10 + l as u64)),
        })
        .collect();
    let mut c = InterdependentCascade::new(graphs, deps).unwrap();
    let failures = FailureSet::bernoulli(n, Fx64::ONE.sub(p), &mut Prng::substream(&[seed; 32], 5));
    c.apply_failures(0, &failures).unwrap();
    let mut last = c.stage();
    for _ in 1..64 {
        last = c.stage();
    }
    assert!(!last.changed, "not converged in 64 stages");
    assert!(last.functional.windows(2).all(|w| w[0] == w[1]));
    Fx64::from_ratio(i64::from(last.functional[0]), i64::from(n))
}

#[test]
fn single_network_percolation_matches_cohen_and_gao() {
    // Cohen et al. (2000), Eq. 6: after random removal, a giant component survives while
    // 1 − p_c = 1/(κ₀ − 1) is not exceeded; Erdős–Rényi with mean degree k has κ₀ = k + 1, so
    // p_c = 1/k = 1/4 here (TEL-01 known result). Above it the share follows Eq. 7 with n = 1.
    let above = mutual_giant_share(1, Fx64::HALF, 1);
    let theory = gao_p_inf(Fx64::HALF, 4, 1);
    assert!(above.sub(theory).abs() < Fx64::from_ratio(2, 100), "{above:?} vs {theory:?}");
    let below = mutual_giant_share(1, Fx64::from_ratio(3, 20), 2);
    assert!(below < Fx64::from_ratio(2, 100), "below p_c: {below:?}");
}

#[test]
fn two_interdependent_networks_match_buldyrev() {
    // Buldyrev et al. (2010), Eq. 22: p_c = 2.4554 / k = 0.614 at k = 4 (INF-08, TEL-06). Above
    // it the mutual giant component follows Gao et al. (2011), Eq. 7, with n = 2; below it the
    // networks collapse.
    let p = Fx64::from_ratio(3, 4);
    let above = mutual_giant_share(2, p, 3);
    let theory = gao_p_inf(p, 4, 2);
    assert!(above.sub(theory).abs() < Fx64::from_ratio(2, 100), "{above:?} vs {theory:?}");
    let below = mutual_giant_share(2, Fx64::from_ratio(55, 100), 4);
    assert!(below < Fx64::from_ratio(2, 100), "below p_c: {below:?}");
}

#[test]
fn interdependent_rejects_bad_dependencies() {
    let g = || er(16, 16, 1, 1);
    let id: Vec<u32> = (0..16).collect();
    let dep = |a, b, map: &Vec<u32>| Dependency { a, b, map: map.clone() };
    assert!(InterdependentCascade::new(vec![g(), g()], vec![]).is_err());
    assert!(InterdependentCascade::new(vec![g(), g()], vec![dep(0, 0, &id)]).is_err());
    assert!(InterdependentCascade::new(vec![g(), g()], vec![dep(0, 1, &vec![0; 16])]).is_err());
    assert!(InterdependentCascade::new(vec![g(), g(), g()], vec![dep(0, 1, &id), dep(1, 0, &id)]).is_err());
    assert!(InterdependentCascade::new(vec![g(), g(), g()], vec![dep(0, 1, &id), dep(1, 2, &id)]).is_ok());
}

#[test]
fn gnp_has_the_expected_edge_count() {
    // E[edges] = p n(n − 1)/2 = 3,998 (σ ≈ 63) and p n(n − 1) = 7,996 (σ ≈ 89) for directed.
    let p = Fx64::from_ratio(1, 500);
    let und = gnp_undirected(2_000, p, &mut Prng::substream(&[1; 32], 2));
    assert!((3_998 - 260..=3_998 + 260).contains(&und.len()), "{}", und.len());
    let mut seen = alloc::collections::BTreeSet::new();
    for &(v, w) in &und {
        assert!(w < v && v < 2_000);
        assert!(seen.insert((v, w)));
    }
    let dir = gnp_directed(2_000, p, &mut Prng::substream(&[1; 32], 2));
    assert!((7_996 - 360..=7_996 + 360).contains(&dir.len()), "{}", dir.len());
    assert!(dir.iter().all(|&(a, b)| a != b && a < 2_000 && b < 2_000));
    assert!(dir.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(gnp_undirected(5, Fx64::ONE, &mut Prng::substream(&[0; 32], 0)).len(), 10);
    assert_eq!(gnp_directed(5, Fx64::ONE, &mut Prng::substream(&[0; 32], 0)).len(), 20);
    assert_eq!(gnp_undirected(5, Fx64::ZERO, &mut Prng::substream(&[0; 32], 0)), Vec::<(u32, u32)>::new());
}

#[test]
fn configuration_model_keeps_degrees_up_to_erased_stubs() {
    let degrees = vec![3u32; 1_000];
    let (edges, erased) = erased_configuration(&degrees, &mut Prng::substream(&[2; 32], 1));
    let g = Graph::from_edges(1_000, &edges, false).unwrap();
    let total: u32 = (0..1_000).map(|v| u32::try_from(g.neighbors(v).len()).unwrap()).sum();
    assert_eq!(total + erased, 3_000);
    assert!(erased < 30, "{erased}");
    let perm = random_permutation(100, &mut Prng::substream(&[3; 32], 4));
    let mut sorted = perm.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..100).collect::<Vec<u32>>());
}

#[test]
fn betweenness_of_small_graphs_is_exact() {
    let path = Graph::from_edges(5, &[(0, 1), (1, 2), (2, 3), (3, 4)], false).unwrap();
    let l = loads_for_test(&path, &[true; 5], false);
    let one = 1i64 << 32;
    assert_eq!(l, vec![0, 6 * one, 8 * one, 6 * one, 0]);
    let with_ends = loads_for_test(&path, &[true; 5], true);
    assert_eq!(with_ends[0], 8 * one); // 4 paths starting + 4 ending
    // A 4-cycle: each opposite pair has two shortest paths, so every node carries 1/2 per ordered
    // pair of its two neighbours: 1 in total.
    let cycle = Graph::from_edges(4, &[(0, 1), (1, 2), (2, 3), (3, 0)], false).unwrap();
    assert_eq!(loads_for_test(&cycle, &[true; 4], false), vec![one; 4]);
    let star = Graph::from_edges(6, &[(0, 1), (0, 2), (0, 3), (0, 4), (0, 5)], false).unwrap();
    assert_eq!(loads_for_test(&star, &[true; 6], false)[0], 20 * one);
}

#[test]
fn homogeneous_graphs_do_not_cascade_under_random_breakdown() {
    // Motter & Lai (2002), Fig. 2: on homogeneous graphs (all degree 3, N = 5,000) random
    // breakdown triggers no cascade even at α = 0.05: G = N′/N stays close to 1 (TEL-01 A1).
    let (edges, _) = erased_configuration(&vec![3u32; 5_000], &mut Prng::substream(&[7; 32], 1));
    let g = Graph::from_edges(5_000, &edges, false).unwrap();
    let mut ml = MotterLai::new(&g, Fx64::from_ratio(5, 100), false).unwrap();
    let before = ml.largest_component();
    ml.trigger_random(&mut Prng::substream(&[7; 32], 3)).unwrap();
    for _ in 0..8 {
        if ml.round().removed_now == 0 {
            break;
        }
    }
    let after = ml.largest_component();
    assert!(i64::from(after) * 100 >= i64::from(before) * 95, "G = {after}/{before}");
    assert!(ml.trigger_random(&mut Prng::substream(&[7; 32], 3)).is_err());
}

#[test]
fn large_tolerance_removes_only_the_trigger() {
    let g = er(300, 450, 9, 1);
    let mut ml = MotterLai::new(&g, Fx64::from_int(1_000), true).unwrap();
    let v = ml.trigger_random(&mut Prng::substream(&[9; 32], 3)).unwrap();
    let r = ml.round();
    assert_eq!((r.removed_now, r.alive), (0, 299));
    assert!(!ml.is_alive(v));
    assert!(MotterLai::new(&g, Fx64::ONE.neg(), false).is_err());
}

#[test]
fn threshold_cascade_runs_down_a_chain_one_link_per_round() {
    // 0 → 1 → … → 9: each node has one exposure; 5 · 1 > 1 fails it (FIN-04 rule).
    let edges: Vec<(u32, u32)> = (0..9).map(|i| (i, i + 1)).collect();
    let g = Graph::from_edges(10, &edges, true).unwrap();
    let mut src = Prng::substream(&[0; 32], 0);
    // Find a seed word that shocks node 0 through the uniform draw only.
    let start = loop {
        let s = FailureSet::single_uniform(10, &mut src);
        if s.is_failed(0) {
            break s;
        }
    };
    let mut c = ThresholdCascade::new(&g, &start).unwrap();
    let rule = FractionAbove { num: 1, den: 5 };
    for r in 1..=9 {
        assert_eq!(c.round(&rule).new_failures, 1, "round {r}");
    }
    let last = c.round(&rule);
    assert_eq!((last.new_failures, last.total_failed), (0, 10));
    assert_eq!(c.exposures(0), 0);
}

/// INF-08-shaped run: two layers, 64 stages of (stage, functional and giant counts).
fn interdependent_digest(seed: u8) -> [u8; 32] {
    let n = 2_048u32;
    let graphs = vec![er(n, 2 * n, seed, 1), er(n, 2 * n, seed, 2)];
    let map = random_permutation(n, &mut Prng::substream(&[seed; 32], 4));
    let mut c = InterdependentCascade::new(graphs, vec![Dependency { a: 0, b: 1, map }]).unwrap();
    let f = FailureSet::bernoulli(n, Fx64::from_ratio(35, 100), &mut Prng::substream(&[seed; 32], 5));
    c.apply_failures(0, &f).unwrap();
    let mut cps = Vec::new();
    for _ in 0..64 {
        let s = c.stage();
        let mut w = CheckpointWriter::new();
        w.u8(u8::try_from(s.stage).unwrap());
        for (f, g) in s.functional.iter().zip(&s.giant) {
            w.u16(u16::try_from(*f).unwrap()).u16(u16::try_from(*g).unwrap());
        }
        cps.push(w.finish().unwrap());
    }
    trace_digest(&cps)
}

/// FIN-04-shaped run: directed G(n, p), one random shock, rounds of (round, new, total).
fn threshold_digest(seed: u8) -> [u8; 32] {
    let edges = gnp_directed(1_000, Fx64::from_ratio(4, 999), &mut Prng::substream(&[seed; 32], 2));
    let g = Graph::from_edges(1_000, &edges, true).unwrap();
    let start = FailureSet::single_uniform(1_000, &mut Prng::substream(&[seed; 32], 3));
    let mut c = ThresholdCascade::new(&g, &start).unwrap();
    let mut cps = Vec::new();
    for _ in 0..64 {
        let r = c.round(&FractionAbove { num: 1, den: 5 });
        let mut w = CheckpointWriter::new();
        w.u16(u16::try_from(r.round).unwrap()).u16(u16::try_from(r.new_failures).unwrap());
        w.u16(u16::try_from(r.total_failed).unwrap());
        cps.push(w.finish().unwrap());
    }
    trace_digest(&cps)
}

/// TEL-01-shaped run: one trigger, rounds of (round, removed, reachable pairs).
fn motter_lai_digest(seed: u8) -> [u8; 32] {
    let g = er(256, 300, seed, 1);
    let mut ml = MotterLai::new(&g, Fx64::from_ratio(1, 10), false).unwrap();
    ml.trigger_random(&mut Prng::substream(&[seed; 32], 3)).unwrap();
    let mut cps = Vec::new();
    for _ in 0..8 {
        let r = ml.round();
        let mut w = CheckpointWriter::new();
        w.u8(u8::try_from(r.round).unwrap()).u32(r.removed_now).u64(r.reachable_pairs);
        cps.push(w.finish().unwrap());
    }
    trace_digest(&cps)
}

#[test]
fn same_seed_same_trace() {
    // Pinned regression vectors: any change of draw order, arithmetic or tie rule shows here.
    let pinned = [
        "cf7eb9880d1e36ae8b0a84476d9beeb53b5a1763936ee5d35ceaf325c9c412b7",
        "b0c7f669bba81ec91c64362dc97fa4ecab8a607680ed46c1732cebe1ee082557",
        "645e6358f9c77bde798c790d44cef7130137f637722f8fa3111788a17e82b273",
    ];
    for (f, pin) in [interdependent_digest, threshold_digest, motter_lai_digest].into_iter().zip(pinned) {
        let a = f(5);
        assert_eq!(a, f(5));
        assert_eq!(hex::encode(a), pin);
        assert_ne!(a, f(6));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn higher_threshold_never_fails_more(seed in any::<[u8; 32]>(), num in 1u32..5) {
        let edges = gnp_directed(200, Fx64::from_ratio(3, 199), &mut Prng::substream(&seed, 2));
        let g = Graph::from_edges(200, &edges, true).unwrap();
        let start = FailureSet::bernoulli(200, Fx64::from_ratio(1, 50), &mut Prng::substream(&seed, 3));
        let run = |num: u32| {
            let mut c = ThresholdCascade::new(&g, &start).unwrap();
            let mut total = start.count();
            for _ in 0..200 {
                total = c.round(&FractionAbove { num, den: 10 }).total_failed;
            }
            total
        };
        prop_assert!(run(num + 1) <= run(num));
    }

    #[test]
    fn union_find_matches_reachability(seed in any::<[u8; 32]>()) {
        let edges = gnm_undirected(60, 50, &mut Prng::substream(&seed, 1)).unwrap();
        let g = Graph::from_edges(60, &edges, false).unwrap();
        let alive = [true; 60];
        // Breadth-first reachability as the reference.
        let mut expected = 0u64;
        for s in 0..60u32 {
            let mut seen = [false; 60];
            let mut stack = vec![s];
            seen[s as usize] = true;
            while let Some(v) = stack.pop() {
                for &w in g.neighbors(v) {
                    if !seen[w as usize] {
                        seen[w as usize] = true;
                        stack.push(w);
                    }
                }
            }
            expected += u64::try_from(seen.iter().filter(|x| **x).count()).unwrap() - 1;
        }
        prop_assert_eq!(reachable_pairs(&g, &alive), expected);
    }

    #[test]
    fn cascade_functional_counts_never_increase(seed in any::<u8>()) {
        let n = 512u32;
        let graphs = vec![er(n, n * 2, seed, 1), er(n, n * 2, seed, 2), er(n, n * 2, seed, 3)];
        let deps = vec![
            Dependency { a: 0, b: 1, map: random_permutation(n, &mut Prng::substream(&[seed; 32], 7)) },
            Dependency { a: 0, b: 2, map: random_permutation(n, &mut Prng::substream(&[seed; 32], 8)) },
        ];
        let mut c = InterdependentCascade::new(graphs, deps).unwrap();
        c.apply_failures(0, &FailureSet::bernoulli(n, Fx64::from_ratio(3, 10), &mut Prng::substream(&[seed; 32], 5))).unwrap();
        let mut prev = vec![n; 3];
        let mut stopped = false;
        for _ in 0..64 {
            let s = c.stage();
            prop_assert!(s.functional.iter().zip(&prev).all(|(a, b)| a <= b));
            prop_assert!(!(stopped && s.changed));
            stopped |= !s.changed;
            prev = s.functional;
        }
    }
}
