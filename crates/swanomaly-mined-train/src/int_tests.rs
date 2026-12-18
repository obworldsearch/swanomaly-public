//! Tests of the integer network, the training unit and the integer model service (ADR 0129). The toy task is a stand-in with a known
//! answer; nothing here says it is an AI table. The ATM-03 tests at the end use the real simulator.

use swanomaly_primitives::hash::tagged_hash_parts;

use crate::intagg::{Defence, IntService, Round, clip_l2, isqrt, trimmed_mean};
use crate::intnet::{FRAC, Model, ONE, Shape, sigmoid_q16};
use crate::tables::Atm03Task;
use crate::task::{TaskMember, TrainTask, run_unit, vector_hash};
use crate::{UnitSpec, certify, challenge, commit, open};

/// A toy task: two features in ±1 and a constant; the label is `x0 + x1/2 > 0`, flipped for about 5 % of the runs.
struct Toy;
impl TrainTask for Toy {
    const TABLE_ID: u32 = 9_999;
    const DIM: usize = 3;
    fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
        let h = tagged_hash_parts("test/toy", &[seed]);
        let q = |b: [u8; 2]| i64::from(u16::from_le_bytes(b)) - 32_768; // ±0.5 in Q16
        let x0 = i32::try_from(q([h[0], h[1]]) * 2).unwrap();
        let x1 = i32::try_from(q([h[2], h[3]]) * 2).unwrap();
        let clean = i64::from(x0) + i64::from(x1) / 2 > 0;
        let flip = h[4] < 13; // 13 / 256 ≈ 5 %
        Some((vec![x0, x1, i32::try_from(ONE).unwrap()], clean ^ flip))
    }
}

fn spec(runs: u32, miner: u8, unit_no: u64, version: u32) -> UnitSpec {
    UnitSpec { table_id: Toy::TABLE_ID, model_version: version, miner: [miner; 32], unit_no, runs }
}

fn validation_set(n: usize) -> Vec<(Vec<i32>, bool)> {
    (0..n)
        .map(|i| {
            let mut seed = [0u8; 32];
            seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
            seed[31] = 0xAA; // a seed space no miner unit uses
            Toy::example(&seed).unwrap()
        })
        .collect()
}

fn defence() -> Defence {
    Defence { clip: 4 * ONE, trim: (1, 4), tolerance: 0 }
}

/// A round of `miners` honest units against the current model.
fn honest_round(svc: &IntService, miners: u8, round: u64) -> Vec<Vec<i64>> {
    (0..miners).map(|m| run_unit::<Toy>(&spec(16, m, round, 1), svc.model()).unwrap().contribution).collect()
}

#[test]
fn the_sigmoid_is_monotone_bounded_and_centred() {
    assert_eq!(sigmoid_q16(0), ONE / 2);
    let mut prev = -1;
    for x in (-10 * ONE..=10 * ONE).step_by(997) {
        let p = sigmoid_q16(x);
        assert!((0..=ONE).contains(&p));
        assert!(p >= prev, "monotone at {x}");
        prev = p;
    }
    assert_eq!(sigmoid_q16(-100 * ONE), sigmoid_q16(-8 * ONE));
    assert!(sigmoid_q16(8 * ONE - 1) > ONE - 100);
}

#[test]
fn model_hash_and_init_are_deterministic_and_distinct() {
    let shape = Shape { dim: 3, hidden: 4 };
    let a = Model::init(shape, &[1; 32]);
    let b = Model::init(shape, &[1; 32]);
    let c = Model::init(shape, &[2; 32]);
    assert_eq!(a, b);
    assert_eq!(a.hash(), b.hash());
    assert_ne!(a.hash(), c.hash());
    assert_eq!(a.weights().len(), shape.params());
    assert_ne!(Model::zeros(Shape { dim: 3, hidden: 0 }).hash(), Model::zeros(Shape { dim: 3, hidden: 4 }).hash());
}

#[test]
fn isqrt_is_exact_and_clip_bounds_the_norm() {
    for n in [0u128, 1, 2, 3, 4, 15, 16, 17, 99, 1 << 60, (1 << 60) + 1, u128::from(u64::MAX), u128::MAX >> 4] {
        let r = isqrt(n);
        assert!(r * r <= n && (r + 1) * (r + 1) > n, "isqrt({n}) = {r}");
    }
    let v = vec![3_000_000i64, -4_000_000, 0];
    let c = clip_l2(&v, 1_000_000);
    let sq: u128 = c.iter().map(|&x| u128::from(x.unsigned_abs()).pow(2)).sum();
    assert!(isqrt(sq) <= 1_000_000, "norm after clip {}", isqrt(sq));
    assert!(c[0] > 0 && c[1] < 0, "direction kept");
    assert_eq!(clip_l2(&[1, 2, 3], 1_000_000), vec![1, 2, 3]);
}

#[test]
fn trimmed_mean_drops_the_extremes() {
    let ups = vec![vec![1i64], vec![2], vec![3], vec![4], vec![1_000_000]];
    assert_eq!(trimmed_mean(&ups, 1, 5), vec![3]); // cut 1 at each end: 2, 3, 4
    assert_eq!(trimmed_mean(&ups, 0, 1), vec![200_002]);
    assert_eq!(trimmed_mean(&[], 1, 4), Vec::<i64>::new());
    assert_eq!(trimmed_mean(&[vec![7i64]], 1, 2), vec![7], "a single contribution is never trimmed away");
}

#[test]
fn the_same_example_gives_the_same_gradient_bits() {
    let model = Model::init(Shape { dim: 3, hidden: 5 }, &[7; 32]);
    let seed = [5u8; 32];
    let (f, y) = Toy::example(&seed).unwrap();
    let mut g1 = vec![0i64; model.shape().params()];
    let mut g2 = vec![0i64; model.shape().params()];
    let l1 = model.add_gradient(&f, y, &mut g1);
    let l2 = model.add_gradient(&f, y, &mut g2);
    assert_eq!((g1.clone(), l1), (g2, l2));
    assert_eq!(vector_hash(&g1), vector_hash(&g1));
    assert!(g1.iter().any(|&v| v != 0));
}

#[test]
fn a_unit_trained_by_many_miners_learns_the_toy_task() {
    for hidden in [0usize, 6] {
        let shape = Shape { dim: 3, hidden };
        let mut svc = IntService::new(Model::init(shape, &[3; 32]), validation_set(2_000), defence());
        let start = svc.loss();
        let mut accepted = 0;
        for r in 0..80u64 {
            let contributions = honest_round(&svc, 20, r);
            // Learning rate fixed in advance per shape: 1.0 for the logistic model, 0.25 for the network.
            let lr = if hidden == 0 { ONE } else { ONE / 4 };
            if matches!(svc.round(&contributions, lr), Round::Accepted { .. }) {
                accepted += 1;
            }
        }
        let end = svc.loss();
        assert!(end * 2 < start, "hidden {hidden}: loss {start} -> {end}");
        // The strict gate (tolerance 0) refuses some rounds on a noisy validation set; the count is a diagnostic, not a property.
        println!("hidden {hidden}: accepted {accepted} of 80, loss {start} -> {end}");
        let acc = validation_set(2_000).iter().filter(|(x, y)| (svc.model().predict(x) >= ONE / 2) == *y).count();
        assert!(acc > 1_700, "hidden {hidden}: accuracy {acc} / 2000 (label noise is 5 %)");
    }
}

#[test]
fn honest_units_are_certified_and_the_work_must_be_done() {
    let model = Model::init(Shape { dim: 3, hidden: 4 }, &[9; 32]);
    let member = TaskMember::<Toy>::new(&model);
    let members: [&dyn crate::Member; 2] = [&member, &member];
    let s = spec(24, 4, 0, 1);
    let work = run_unit::<Toy>(&s, &model).unwrap();
    let c = commit(s, &work.leaves, work.contribution_hash, 100);
    let beacon = [0xBE; 32];
    let k = 24; // challenge every run: a full check
    let idx = challenge(&c.hash(), &beacon, s.runs, k);
    let ok = open(&work.leaves, &idx);
    assert_eq!(certify(&c, &ok, &beacon, k, members), crate::Verdict::Certified);

    // A lazy miner: runs 0..12 are made up (no simulation, no gradient), the rest are real.
    let mut lazy = work.leaves.clone();
    for (i, leaf) in lazy.iter_mut().enumerate().take(12) {
        *leaf = tagged_hash_parts("fake", &[&(i as u64).to_le_bytes()]);
    }
    let c2 = commit(s, &lazy, work.contribution_hash, 100);
    let idx2 = challenge(&c2.hash(), &beacon, s.runs, k);
    assert_eq!(
        certify(&c2, &open(&lazy, &idx2), &beacon, k, members),
        crate::Verdict::Rejected(crate::Reason::WrongRun)
    );

    // A miner who trained against a stale model version: his leaves differ from what the members compute with the current one.
    let stale_model = Model::init(Shape { dim: 3, hidden: 4 }, &[8; 32]);
    let stale = run_unit::<Toy>(&s, &stale_model).unwrap();
    let c3 = commit(s, &stale.leaves, stale.contribution_hash, 100);
    let idx3 = challenge(&c3.hash(), &beacon, s.runs, k);
    assert_eq!(
        certify(&c3, &open(&stale.leaves, &idx3), &beacon, k, members),
        crate::Verdict::Rejected(crate::Reason::WrongRun)
    );

    // A different unit number gives different seeds, hence different leaves: a unit cannot be replayed under another number.
    let other = run_unit::<Toy>(&spec(24, 4, 1, 1), &model).unwrap();
    assert_ne!(other.leaves, work.leaves);
}

#[test]
fn the_defence_holds_up_to_the_trimmed_share_and_not_beyond() {
    let shape = Shape { dim: 3, hidden: 0 };
    // 20 miners, a quarter trimmed at each end (5): up to 5 coordinated attackers are removed per coordinate; 6 are not.
    let run = |defence: Defence, attackers: usize| -> (u128, u128) {
        let mut svc = IntService::new(Model::zeros(shape), validation_set(2_000), defence);
        let start = svc.loss();
        for r in 0..80u64 {
            let mut contributions = honest_round(&svc, 20, r);
            // The attackers send the opposite gradient, 50 times too large.
            for c in contributions.iter_mut().take(attackers) {
                for v in c.iter_mut() {
                    *v = -*v * 50;
                }
            }
            let _ = svc.round(&contributions, ONE);
        }
        (start, svc.loss())
    };
    let (start, defended) = run(defence(), 4); // 20 %: inside the trimmed share
    let (_, naked) = run(Defence { clip: i64::MAX / 4, trim: (0, 1), tolerance: u128::MAX / 2 }, 4);
    let (_, beyond) = run(defence(), 6); // 30 %: above the trimmed share
    println!("loss {start} -> defended 20 % {defended}, undefended 20 % {naked}, defended 30 % {beyond}");
    assert!(defended * 2 < start, "defended loss {start} -> {defended}");
    assert!(naked > defended * 2, "undefended {naked} should be clearly worse than defended {defended}");
    // The documented limit: above the trimmed share the attackers leak into the average, and the model learns less.
    assert!(beyond > defended, "30 % attackers should hurt more than 20 %: {beyond} vs {defended}");
}

#[test]
fn a_bad_round_is_rolled_back_and_keeps_the_model() {
    let mut svc = IntService::new(Model::zeros(Shape { dim: 3, hidden: 0 }), validation_set(1_000), defence());
    for r in 0..20u64 {
        let c = honest_round(&svc, 12, r);
        let _ = svc.round(&c, ONE);
    }
    let (model, head, versions) = (svc.model().clone(), svc.chain_head(), svc.versions());
    // Every contributor sends the same harmful vector (above the trimmed share): the validation gate refuses it.
    let harmful: Vec<Vec<i64>> = (0..12).map(|_| vec![ONE, ONE, 0]).collect();
    let verdict = svc.round(&harmful, 4 * ONE);
    assert!(matches!(verdict, Round::RolledBack { .. }), "{verdict:?}");
    assert_eq!(*svc.model(), model);
    assert_eq!(svc.versions(), versions);
    assert_ne!(svc.chain_head(), head, "the refusal is recorded in the chain");
}

#[test]
fn the_model_is_a_pure_function_of_the_accepted_contributions() {
    let build = || {
        let mut svc =
            IntService::new(Model::init(Shape { dim: 3, hidden: 4 }, &[1; 32]), validation_set(500), defence());
        for r in 0..10u64 {
            let c = honest_round(&svc, 8, r);
            let _ = svc.round(&c, ONE / 2);
        }
        (svc.model().hash(), svc.chain_head())
    };
    assert_eq!(build(), build());
    let _ = FRAC;
}

#[test]
fn atm03_units_recompute_bit_for_bit_with_the_real_simulator() {
    let model = Model::zeros(Shape { dim: Atm03Task::DIM, hidden: 0 });
    let s = UnitSpec { table_id: Atm03Task::TABLE_ID, model_version: 1, miner: [3; 32], unit_no: 0, runs: 4 };
    let work = run_unit::<Atm03Task>(&s, &model).unwrap();
    let member = TaskMember::<Atm03Task>::new(&model);
    let members: [&dyn crate::Member; 2] = [&member, &member];
    let c = commit(s, &work.leaves, work.contribution_hash, 10);
    let beacon = [0x5A; 32];
    let idx = challenge(&c.hash(), &beacon, s.runs, 4);
    assert_eq!(certify(&c, &open(&work.leaves, &idx), &beacon, 4, members), crate::Verdict::Certified);
    // A wrong model for the table is refused outright.
    assert!(run_unit::<Atm03Task>(&s, &Model::zeros(Shape { dim: 4, hidden: 0 })).is_none());
}

#[test]
fn the_sentinel_ranks_most_likely_first_and_the_reliability_table_adds_up() {
    use crate::sentinel::{rank_seeds, reliability};
    // An untrained model says 0.5 everywhere: the ranking keeps the order and drops nothing.
    let model = Model::zeros(Shape { dim: Atm03Task::DIM, hidden: 0 });
    let seeds: Vec<[u8; 32]> = (0..6u8).map(|i| [i; 32]).collect();
    let ranked = rank_seeds(Atm03Task::TABLE_ID, &model, &seeds);
    assert_eq!(ranked.len(), 6);
    assert!(ranked.iter().all(|s| s.probability == ONE / 2));
    assert_eq!(ranked.iter().map(|s| s.seed).collect::<Vec<_>>(), seeds, "ties keep the input order");
    // A table that is not an AI table gives nothing.
    assert_eq!(rank_seeds(1, &model, &seeds), Vec::new());
    // A trained toy model: the reliability table counts every example once and the high bins hold more positives than the low ones.
    let mut svc = IntService::new(Model::zeros(Shape { dim: 3, hidden: 0 }), validation_set(1_000), defence());
    for r in 0..40u64 {
        let c = honest_round(&svc, 12, r);
        let _ = svc.round(&c, ONE);
    }
    let set = validation_set(2_000);
    let table = reliability(svc.model(), &set, 10);
    assert_eq!(table.iter().map(|b| b.count).sum::<u64>(), 2_000);
    assert_eq!(table.iter().map(|b| b.positives).sum::<u64>(), set.iter().filter(|(_, y)| *y).count() as u64);
    let rate = |bins: &[crate::sentinel::Bin]| {
        let (n, p) = bins.iter().fold((0u64, 0u64), |(n, p), b| (n + b.count, p + b.positives));
        p as f64 / n.max(1) as f64
    };
    assert!(rate(&table[8..]) > rate(&table[..2]) + 0.5, "high predictions are mostly positive, low ones mostly not");
}
