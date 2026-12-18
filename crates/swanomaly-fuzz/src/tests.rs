use std::sync::Arc;

use super::*;

#[test]
fn mutations_are_bounded_and_reproducible() {
    let seed = b"swanomaly fuzz seed".to_vec();
    let run = |s: u64| {
        let mut rng = Rng::new(s);
        (0..500).map(|_| mutate(&mut rng, &seed, b"other")).collect::<Vec<_>>()
    };
    let a = run(42);
    assert_eq!(a, run(42), "same seed, same inputs");
    assert_ne!(a, run(43));
    assert!(a.iter().all(|m| m.len() <= MAX_INPUT));
    assert!(a.iter().any(|m| m != &seed));
}

#[test]
fn a_panicking_target_is_reported_with_its_input() {
    install_quiet_hook();
    let target = Target {
        name: "toy",
        seeds: vec![vec![1, 2, 3]],
        run: Box::new(|d| {
            assert!(d.first() != Some(&0xff), "toy decoder breaks on 0xff");
            if d.len() == 3 { Outcome::Accepted } else { Outcome::Rejected }
        }),
    };
    let report = fuzz(&target, &mut Rng::new(1), Budget::Execs(20_000));
    assert_eq!(report.execs, 20_000);
    assert!(report.accepted > 0);
    let crash = report.crashes.first().expect("the 0xff input is found");
    assert_eq!(crash.input.first(), Some(&0xff));
    assert!(crash.message.contains("toy decoder breaks on 0xff"), "{}", crash.message);
}

/// Every real target runs its seeds and a few hundred mutations without a failure (the full
/// bounded run is `just fuzz`).
#[test]
fn every_target_survives_a_short_run() {
    install_quiet_hook();
    let harness = Arc::new(targets::Harness::new().unwrap());
    let list = targets::targets(&harness);
    assert_eq!(list.len(), 14);
    for (i, t) in (1u64..).zip(&list) {
        assert!(!t.seeds.is_empty(), "{} has seeds", t.name);
        for seed in &t.seeds {
            assert!(execute(t, seed).is_ok(), "{}: a seed fails", t.name);
        }
        let report = fuzz(t, &mut Rng::new(i), Budget::Execs(300));
        assert!(report.crashes.is_empty(), "{}: {:?}", t.name, report.crashes.first().map(|c| &c.message));
    }
}

/// ADR 0142: a block whose training step is wrong (the node skipped it) is refused by a node that trains, whatever else is right.
#[test]
fn a_block_with_a_skipped_training_step_is_refused() {
    install_quiet_hook();
    let harness = targets::Harness::new().unwrap();
    assert!(harness.refuses_a_skipped_training_step().unwrap());
}
