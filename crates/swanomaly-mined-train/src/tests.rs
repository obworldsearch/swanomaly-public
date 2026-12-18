//! Tests of the certification layer. The simulator used to give the runs substance is PHY-12 v2 (fast, deterministic): a stand-in for an
//! AI table, which does not exist yet; nothing here says PHY-12 is one.

use swanomaly_primitives::hash::tagged_hash_parts;
use table_phy_12_v2::{CHECKPOINTS, Phy12};

use super::*;

const K: usize = CHECKPOINTS;

fn spec(runs: u32) -> UnitSpec {
    UnitSpec { table_id: 23_012, model_version: 7, miner: [9; 32], unit_no: 3, runs }
}

/// A member that recomputes with the real simulator.
struct Real;
impl Member for Real {
    fn recompute(&self, spec: &UnitSpec, index: u32) -> Option<Hash> {
        recompute_leaf::<Phy12, K>(spec, index)
    }
}

/// A member that knows the true leaves (fast, for the Monte Carlo tests), or is unreachable, or lies.
struct Table(Vec<Hash>, Mode);
#[derive(Clone, Copy)]
enum Mode {
    Honest,
    Down,
    Lies,
}
impl Member for Table {
    fn recompute(&self, _spec: &UnitSpec, index: u32) -> Option<Hash> {
        match self.1 {
            Mode::Honest => self.0.get(index as usize).copied(),
            Mode::Down => None,
            Mode::Lies => self.0.get(index as usize).map(|h| tagged_hash_parts("test/lie", &[h])),
        }
    }
}

fn honest_leaves(spec: &UnitSpec) -> Vec<Hash> {
    (0..spec.runs).map(|i| recompute_leaf::<Phy12, K>(spec, i).unwrap()).collect()
}

fn fake_leaves(runs: u32) -> Vec<Hash> {
    (0..runs).map(|i| tagged_hash_parts("test/leaf", &[&i.to_le_bytes()])).collect()
}

fn beacon(n: u64) -> Hash {
    tagged_hash_parts("test/beacon", &[&n.to_le_bytes()])
}

#[test]
fn seeds_are_bound_to_table_version_miner_unit_and_index() {
    let base = spec(10);
    let s = run_seed(&base, 4);
    assert_eq!(s, run_seed(&base, 4));
    for other in [
        UnitSpec { table_id: base.table_id + 1, ..base },
        UnitSpec { model_version: 8, ..base },
        UnitSpec { miner: [8; 32], ..base },
        UnitSpec { unit_no: 4, ..base },
    ] {
        assert_ne!(s, run_seed(&other, 4));
    }
    assert_ne!(s, run_seed(&base, 5));
    assert_ne!(base.id(), UnitSpec { runs: 11, ..base }.id());
}

#[test]
fn an_honest_unit_is_certified_by_two_real_members() {
    let sp = spec(32);
    let leaves = honest_leaves(&sp);
    let c = commit(sp, &leaves, [1; 32], 100);
    let b = beacon(1);
    let idx = challenge(&c.hash(), &b, sp.runs, 8);
    assert_eq!(idx.len(), 8);
    let openings = open(&leaves, &idx);
    assert_eq!(certify(&c, &openings, &b, 8, [&Real, &Real]), Verdict::Certified);
}

#[test]
fn a_miner_who_did_not_compute_a_challenged_run_is_rejected() {
    let sp = spec(32);
    let mut leaves = honest_leaves(&sp);
    let c_honest = commit(sp, &leaves, [1; 32], 100);
    let b = beacon(2);
    let idx = challenge(&c_honest.hash(), &b, sp.runs, 8);
    // He fabricated every run: the commitment is over made-up leaves, and the challenge is drawn from that commitment.
    leaves = fake_leaves(sp.runs);
    let c = commit(sp, &leaves, [1; 32], 100);
    let idx2 = challenge(&c.hash(), &b, sp.runs, 8);
    assert_ne!(idx, idx2, "the challenge follows the commitment");
    let openings = open(&leaves, &idx2);
    assert_eq!(certify(&c, &openings, &b, 8, [&Real, &Real]), Verdict::Rejected(Reason::WrongRun));
}

#[test]
fn openings_that_are_not_the_challenge_or_do_not_match_the_tree_are_refused() {
    let sp = spec(32);
    let leaves = honest_leaves(&sp);
    let c = commit(sp, &leaves, [1; 32], 100);
    let b = beacon(3);
    let idx = challenge(&c.hash(), &b, sp.runs, 6);
    // He picks the runs he did compute (the first six) instead of the challenged ones.
    let own: Vec<u32> = (0..6).collect();
    if own != idx {
        assert_eq!(certify(&c, &open(&leaves, &own), &b, 6, [&Real, &Real]), Verdict::Rejected(Reason::WrongChallenge));
    }
    // Too few openings.
    assert_eq!(
        certify(&c, &open(&leaves, &idx[..5]), &b, 6, [&Real, &Real]),
        Verdict::Rejected(Reason::WrongChallenge)
    );
    // A tampered proof.
    let mut openings = open(&leaves, &idx);
    openings[0].leaf = tagged_hash_parts("test/forged", &[&openings[0].leaf]);
    assert_eq!(certify(&c, &openings, &b, 6, [&Real, &Real]), Verdict::Rejected(Reason::BadProof));
    // A proof moved to another position.
    let mut openings = open(&leaves, &idx);
    openings[0].proof.index = (openings[0].proof.index + 1) % sp.runs;
    assert!(matches!(certify(&c, &openings, &b, 6, [&Real, &Real]), Verdict::Rejected(_)));
    // A different beacon gives a different challenge: openings for the old one are refused.
    let other = beacon(4);
    if challenge(&c.hash(), &other, sp.runs, 6) != idx {
        assert_eq!(
            certify(&c, &open(&leaves, &idx), &other, 6, [&Real, &Real]),
            Verdict::Rejected(Reason::WrongChallenge)
        );
    }
}

#[test]
fn there_is_no_tolerance_a_missing_or_disagreeing_member_never_certifies() {
    let sp = spec(16);
    let leaves = honest_leaves(&sp);
    let c = commit(sp, &leaves, [1; 32], 100);
    let b = beacon(5);
    let openings = open(&leaves, &challenge(&c.hash(), &b, sp.runs, 4));
    let good = || Table(leaves.clone(), Mode::Honest);
    assert_eq!(certify(&c, &openings, &b, 4, [&good(), &good()]), Verdict::Certified);
    assert_eq!(
        certify(&c, &openings, &b, 4, [&good(), &Table(leaves.clone(), Mode::Down)]),
        Verdict::NotCertified(Uncertain::MemberUnavailable)
    );
    assert_eq!(
        certify(&c, &openings, &b, 4, [&Table(leaves.clone(), Mode::Down), &good()]),
        Verdict::NotCertified(Uncertain::MemberUnavailable)
    );
    assert_eq!(
        certify(&c, &openings, &b, 4, [&good(), &Table(leaves.clone(), Mode::Lies)]),
        Verdict::NotCertified(Uncertain::MembersDisagree)
    );
    // Two members that agree on a wrong value are not the miner's fault if the miner matches them, and are his if not:
    // here both lie in the same way, the miner is honest, so the share is rejected only because he differs from both.
    let both_lie = || Table(leaves.clone(), Mode::Lies);
    assert_eq!(certify(&c, &openings, &b, 4, [&both_lie(), &both_lie()]), Verdict::Rejected(Reason::WrongRun));
}

#[test]
fn the_challenge_is_distinct_in_range_sorted_and_depends_on_commitment_and_beacon() {
    let c = beacon(100);
    let idx = challenge(&c, &beacon(1), 1000, 50);
    assert_eq!(idx.len(), 50);
    assert!(idx.windows(2).all(|w| w[0] < w[1]));
    assert!(idx.iter().all(|&i| i < 1000));
    assert_eq!(idx, challenge(&c, &beacon(1), 1000, 50));
    assert_ne!(idx, challenge(&c, &beacon(2), 1000, 50));
    assert_ne!(idx, challenge(&beacon(101), &beacon(1), 1000, 50));
    assert_eq!(challenge(&c, &beacon(1), 10, 10), (0..10).collect::<Vec<_>>());
    assert_eq!(challenge(&c, &beacon(1), 10, 99), (0..10).collect::<Vec<_>>());
    assert_eq!(challenge(&c, &beacon(1), 10, 0), Vec::<u32>::new());
}

/// Each run index is drawn with the same probability: chi-square of the counts over many beacons, 100 runs, 10 challenged.
#[test]
fn the_challenge_has_no_visible_bias() {
    let runs = 100u32;
    let trials = 20_000u64;
    let mut counts = vec![0u64; runs as usize];
    for t in 0..trials {
        for i in challenge(&beacon(1_000_000), &beacon(t), runs, 10) {
            counts[i as usize] += 1;
        }
    }
    let expected = trials as f64 * 10.0 / f64::from(runs);
    let chi2: f64 = counts.iter().map(|&c| (c as f64 - expected).powi(2) / expected).sum();
    // 99 degrees of freedom: mean 99, sd about 14; seven standard deviations is a generous bound for a deterministic test.
    assert!(chi2 < 99.0 + 7.0 * 14.1, "chi-square {chi2}");
}

/// The detection rate of a cheater matches the hypergeometric law, over many commitments (synthetic leaves, true leaves known to the members).
#[test]
fn the_detection_rate_matches_the_exact_escape_probability() {
    let runs = 200u32;
    for (bad, k) in [(1u32, 20u32), (10, 10), (20, 10), (50, 4)] {
        let sp = spec(runs);
        let truth = fake_leaves(runs);
        let trials = 4_000u64;
        let mut escaped = 0u64;
        for t in 0..trials {
            // He corrupts the runs `bad_set` (the first `bad` of a shuffle fixed by the trial) and commits to the mixed leaves.
            let mut leaves = truth.clone();
            let mut order: Vec<u32> = (0..runs).collect();
            let mut prng = swanomaly_prng::Prng::substream(&beacon(t + 5_000_000), 1);
            for j in 0..bad as usize {
                let pick = j + prng.below(runs - u32::try_from(j).unwrap()) as usize;
                order.swap(j, pick);
            }
            for &i in &order[..bad as usize] {
                leaves[i as usize] = tagged_hash_parts("test/bad", &[&t.to_le_bytes(), &i.to_le_bytes()]);
            }
            let c = commit(sp, &leaves, [1; 32], t);
            let b = beacon(t + 77);
            let openings = open(&leaves, &challenge(&c.hash(), &b, runs, k));
            let m = Table(truth.clone(), Mode::Honest);
            if certify(&c, &openings, &b, k, [&m, &Table(truth.clone(), Mode::Honest)]) == Verdict::Certified {
                escaped += 1;
            }
        }
        let p = escape_probability(runs, bad, k);
        let rate = escaped as f64 / trials as f64;
        let sd = (p * (1.0 - p) / trials as f64).sqrt().max(1e-4);
        assert!((rate - p).abs() < 5.0 * sd, "bad {bad}, k {k}: escaped {rate:.4} against {p:.4}");
    }
}

#[test]
fn the_soundness_numbers() {
    assert!((escape_probability(100, 1, 10) - 0.9).abs() < 1e-12);
    assert_eq!(escape_probability(100, 0, 10), 1.0);
    assert_eq!(escape_probability(100, 100, 1), 0.0);
    // One bad run out of 1,000 cannot be caught cheaply: to escape with probability at most 2^-20 one must open nearly everything.
    assert!(min_challenges(1000, 1, 20) > 990);
    // A tenth of the runs corrupted: 2^-40 needs a few hundred openings; the exact value is below the with-replacement bound 263.
    let k = min_challenges(1000, 100, 40);
    assert!((200..=263).contains(&k), "k {k}");
    assert!(escape_probability(1000, 100, k) <= 0.5f64.powi(40));
    assert!(escape_probability(1000, 100, k - 1) > 0.5f64.powi(40));
}

/// Rational deterrence is almost free: the chance of being caught is at least the fraction of runs cheated on (even with one opening), so a
/// miner paid at least his cost never gains by cheating; below that he loses anyway.
#[test]
fn a_lazy_paid_miner_is_deterred_by_a_single_opening() {
    assert!(deters_rational_cheating(64, 1, 1.2));
    assert!(deters_rational_cheating(64, 3, 10.0));
    assert!(deters_rational_cheating(64, 8, 1.2));
    assert!(!deters_rational_cheating(64, 1, 0.9), "paid less than his cost, cheating looks better than honest work");
}

#[test]
fn the_beacon_must_come_later_than_the_commitment() {
    assert!(beacon_is_late_enough(100, 106, 6));
    assert!(!beacon_is_late_enough(100, 105, 6));
}
