//! Tests of the training hub (ADR 0129) with the toy task of `int_tests.rs` (a stand-in with a known answer).

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

use crate::hub::{Hub, HubConfig, Refusal};
use crate::intagg::{Defence, IntService, Round};
use crate::intnet::{Model, ONE, Shape};
use crate::task::{TaskMember, TrainTask, run_unit};
use crate::{Commitment, Member, Reason, UnitSpec, Verdict, commit, open};

struct Toy;
impl TrainTask for Toy {
    const TABLE_ID: u32 = 9_998;
    const DIM: usize = 3;
    fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
        let h = tagged_hash_parts("test/toy-hub", &[seed]);
        let q = |b: [u8; 2]| i64::from(u16::from_le_bytes(b)) - 32_768;
        let x0 = i32::try_from(q([h[0], h[1]]) * 2).unwrap();
        let x1 = i32::try_from(q([h[2], h[3]]) * 2).unwrap();
        let clean = i64::from(x0) + i64::from(x1) / 2 > 0;
        Some((vec![x0, x1, i32::try_from(ONE).unwrap()], clean ^ (h[4] < 13)))
    }
}

fn cfg() -> HubConfig {
    HubConfig { table_id: Toy::TABLE_ID, runs: 16, k: 4, min_lag: 2, min_round: 6, lr: ONE, strikes_to_ban: 2 }
}

fn validation(n: usize) -> Vec<(Vec<i32>, bool)> {
    (0..n)
        .map(|i| {
            let mut seed = [0u8; 32];
            seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
            seed[31] = 0xCC;
            Toy::example(&seed).unwrap()
        })
        .collect()
}

fn hub() -> Hub {
    let service = IntService::new(
        Model::zeros(Shape { dim: 3, hidden: 0 }),
        validation(1_000),
        Defence { clip: 4 * ONE, trim: (1, 4), tolerance: 0 },
    );
    Hub::new(cfg(), service)
}

fn miner(i: u8) -> Hash {
    [i; 32]
}

struct Unit {
    commitment: Commitment,
    contribution: Vec<i64>,
    leaves: Vec<Hash>,
}

/// What an honest miner prepares for the hub's current round.
fn honest(h: &Hub, m: u8, unit_no: u64, height: u64) -> Unit {
    let spec = UnitSpec { table_id: Toy::TABLE_ID, model_version: h.round(), miner: miner(m), unit_no, runs: 16 };
    let w = run_unit::<Toy>(&spec, h.model()).unwrap();
    Unit {
        commitment: commit(spec, &w.leaves, w.contribution_hash, height),
        contribution: w.contribution,
        leaves: w.leaves,
    }
}

/// Commit, wait for the beacon, open, check with two honest members.
fn full(h: &mut Hub, u: &Unit) -> Result<Verdict, Refusal> {
    let ch = h.commit(u.commitment, u.contribution.clone())?;
    let beacon = [0xB0; 32];
    let idx = h.challenge(&ch, &beacon).unwrap();
    let model = h.model().clone();
    let m = TaskMember::<Toy>::new(&model);
    h.open(&ch, u.commitment.height + 2, &beacon, &open(&u.leaves, &idx), [&m as &dyn Member, &m as &dyn Member])
}

#[test]
fn honest_miners_train_the_model_round_after_round() {
    let mut h = hub();
    let start = h.loss();
    for round in 0..40u64 {
        for m in 0..10u8 {
            let u = honest(&h, m, round, 100 + round);
            assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
        }
        assert!(matches!(h.close_round(), Some(Round::Accepted { .. } | Round::RolledBack { .. })));
    }
    assert_eq!(h.round(), 40);
    assert!(h.loss() * 2 < start, "loss {start} -> {}", h.loss());
}

#[test]
fn a_unit_number_is_used_once_and_only_for_the_current_version() {
    let mut h = hub();
    let u = honest(&h, 1, 0, 10);
    assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
    let again = honest(&h, 1, 0, 11);
    assert_eq!(h.commit(again.commitment, again.contribution), Err(Refusal::UnitReused));
    // A unit prepared for a stale version is refused after the round moved.
    for m in 2..8u8 {
        let u = honest(&h, m, 0, 10);
        assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
    }
    let stale = honest(&h, 9, 5, 10); // prepared for round 0
    assert!(h.close_round().is_some());
    assert_eq!(h.commit(stale.commitment, stale.contribution), Err(Refusal::WrongVersion { current: 1 }));
}

#[test]
fn a_contribution_must_match_its_commitment_and_the_model() {
    let mut h = hub();
    let u = honest(&h, 1, 0, 10);
    let mut tampered = u.contribution.clone();
    tampered[0] += 1;
    assert_eq!(h.commit(u.commitment, tampered), Err(Refusal::BadContribution));
    assert_eq!(h.commit(u.commitment, vec![0; 2]), Err(Refusal::BadContribution), "wrong length");
    let mut spec = u.commitment.spec;
    spec.table_id = 1;
    let w = run_unit::<Toy>(&UnitSpec { table_id: Toy::TABLE_ID, ..spec }, h.model()).unwrap();
    let other_table = commit(spec, &w.leaves, w.contribution_hash, 10);
    assert_eq!(h.commit(other_table, w.contribution), Err(Refusal::WrongTable));
    // The refused attempts did not burn the unit number of the honest miner.
    assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
}

#[test]
fn the_beacon_must_be_late_enough() {
    let mut h = hub();
    let u = honest(&h, 1, 0, 50);
    let ch = h.commit(u.commitment, u.contribution.clone()).unwrap();
    let beacon = [1; 32];
    let idx = h.challenge(&ch, &beacon).unwrap();
    let model = h.model().clone();
    let m = TaskMember::<Toy>::new(&model);
    let members = [&m as &dyn Member, &m as &dyn Member];
    assert_eq!(h.open(&ch, 51, &beacon, &open(&u.leaves, &idx), members), Err(Refusal::BeaconTooEarly));
    assert_eq!(
        h.open(&ch, 52, &beacon, &open(&u.leaves, &idx), members),
        Ok(Verdict::Certified),
        "still waiting, now accepted"
    );
    assert_eq!(
        h.open(&ch, 52, &beacon, &open(&u.leaves, &idx), members),
        Err(Refusal::UnknownCommitment),
        "opened once"
    );
}

#[test]
fn a_miner_who_did_not_do_the_work_is_rejected_struck_and_banned() {
    let mut h = hub();
    for unit_no in 0..2u64 {
        let mut u = honest(&h, 5, unit_no, 10);
        // He keeps the honest contribution but made up every leaf (no simulation): any challenged run exposes him.
        u.leaves = (0..16u64).map(|i| tagged_hash_parts("fake", &[&i.to_le_bytes(), &unit_no.to_le_bytes()])).collect();
        let spec = u.commitment.spec;
        u.commitment = commit(spec, &u.leaves, u.commitment.contribution, 10);
        assert_eq!(full(&mut h, &u), Ok(Verdict::Rejected(Reason::WrongRun)));
    }
    assert!(h.is_banned(&miner(5)));
    let u = honest(&h, 5, 2, 10);
    assert_eq!(h.commit(u.commitment, u.contribution), Err(Refusal::Banned));
    assert_eq!(h.pooled(), 0, "nothing of his reached the pool");
}

#[test]
fn an_unreachable_member_never_certifies_and_the_unit_can_be_retried() {
    struct Down;
    impl Member for Down {
        fn recompute(&self, _: &UnitSpec, _: u32) -> Option<Hash> {
            None
        }
    }
    let mut h = hub();
    let u = honest(&h, 1, 0, 10);
    let ch = h.commit(u.commitment, u.contribution.clone()).unwrap();
    let beacon = [2; 32];
    let idx = h.challenge(&ch, &beacon).unwrap();
    let model = h.model().clone();
    let up = TaskMember::<Toy>::new(&model);
    let r = h.open(&ch, 20, &beacon, &open(&u.leaves, &idx), [&up as &dyn Member, &Down as &dyn Member]);
    assert!(matches!(r, Ok(Verdict::NotCertified(_))));
    assert_eq!(h.pooled(), 0);
    let r = h.open(&ch, 20, &beacon, &open(&u.leaves, &idx), [&up as &dyn Member, &up as &dyn Member]);
    assert_eq!(r, Ok(Verdict::Certified));
    assert_eq!(h.pooled(), 1);
    assert!(!h.is_banned(&miner(1)), "an outage is not a strike");
}

#[test]
fn a_round_needs_enough_certified_contributions() {
    let mut h = hub();
    for m in 0..5u8 {
        let u = honest(&h, m, 0, 10);
        assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
    }
    assert_eq!(h.close_round(), None, "5 of 6 needed");
    assert_eq!(h.round(), 0);
    let u = honest(&h, 6, 0, 10);
    assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
    assert!(h.close_round().is_some());
    assert_eq!(h.round(), 1);
    assert_eq!(h.pooled(), 0);
}

#[test]
fn two_hubs_fed_the_same_certified_units_reach_the_same_model_and_chain() {
    let run = || {
        let mut h = hub();
        for round in 0..6u64 {
            for m in 0..8u8 {
                let u = honest(&h, m, round, 10);
                assert_eq!(full(&mut h, &u), Ok(Verdict::Certified));
            }
            let _ = h.close_round();
        }
        (h.model().hash(), h.chain_head())
    };
    assert_eq!(run(), run());
}
