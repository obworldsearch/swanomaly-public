//! Tests of the training step of a block (ADR 0142) and of its golden vectors.

use swanomaly_primitives::hash::{Hash, tagged_hash};

use crate::chain::{
    AI_TABLES, Step, TASK_VERSION, TASK_VERSION_REAL, example_for_table, heldout_sums, initial_model, step_for_table,
    task_dim, train_step,
};
use crate::golden::{self, EXAMPLES, STEPS};
use crate::intagg::clip_l2;
use crate::intnet::{Model, ONE, Shape};
use crate::task::TrainTask;

/// A learning problem that costs nothing: features and label are read from the seed; seeds whose first byte is 255 fail.
struct Toy;

impl TrainTask for Toy {
    const TABLE_ID: u32 = 0;
    const DIM: usize = 3;
    fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
        if seed[0] == 255 {
            return None;
        }
        let f = |i: usize| (i32::from(seed[i]) - 128) * 2_048;
        Some((vec![f(1), f(2), i32::try_from(ONE).unwrap()], seed[3].is_multiple_of(7)))
    }
}

fn seeds(n: u32, salt: u8) -> Vec<Hash> {
    (0..n).map(|i| tagged_hash("test/toy-seed", &[&[salt][..], &i.to_le_bytes()].concat())).collect()
}

#[test]
fn the_update_is_the_clipped_mean_gradient_applied_with_the_learning_rate() {
    let model = Model::from_weights(Shape { dim: 3, hidden: 0 }, vec![1_000, -2_000, 300, 0]).unwrap();
    let train: Vec<Hash> = seeds(40, 1).into_iter().filter(|s| s[0] != 255).collect();
    // By hand: gradients of the examples, sum, mean toward zero, clip, apply.
    let mut sum = vec![0i64; 4];
    for s in &train {
        let (f, y) = Toy::example(s).unwrap();
        model.add_gradient(&f, y, &mut sum);
    }
    let n = i64::try_from(train.len()).unwrap();
    let mean: Vec<i64> = sum.iter().map(|v| v / n).collect();
    for clip in [1, 5_000, i64::MAX / 4] {
        let mut expected = model.clone();
        expected.apply_update(&clip_l2(&mean, clip), 32_768);
        let (got, done) = train_step::<Toy>(&model, &train, 32_768, clip);
        assert_eq!((got, done), (expected, u32::try_from(train.len()).unwrap()));
    }
}

#[test]
fn a_failed_run_is_skipped_and_a_step_without_examples_changes_nothing() {
    let model = initial_model(8_002, 3, 0);
    let mut train = seeds(10, 2);
    let good = train.clone();
    let mut bad = [255u8; 32];
    bad[1] = 9;
    train.insert(3, bad);
    train.push(bad);
    assert_eq!(train_step::<Toy>(&model, &train, 32_768, 262_144), train_step::<Toy>(&model, &good, 32_768, 262_144));
    let (same, done) = train_step::<Toy>(&model, &[bad, bad], 32_768, 262_144);
    assert_eq!((same, done), (model.clone(), 0));
    let h = heldout_sums::<Toy>(&model, &[bad], 6_554);
    assert_eq!((h.n, h.score_num, h.baseline_num), (0, 0, 0));
}

#[test]
fn the_clip_bounds_the_step() {
    let model = Model::zeros(Shape { dim: 3, hidden: 0 });
    let train = seeds(64, 3);
    let (stepped, _) = train_step::<Toy>(&model, &train, ONE, 1_000);
    // lr = 1.0, so the weights moved by the clipped mean itself: its norm is at most the clip.
    let sq: u128 = stepped.weights().iter().map(|w| u128::from(w.unsigned_abs()).pow(2)).sum();
    assert!(sq <= 1_000u128 * 1_000, "moved by sqrt({sq})");
    let (unclipped, _) = train_step::<Toy>(&model, &train, ONE, i64::MAX / 4);
    assert_ne!(stepped, unclipped);
}

#[test]
fn the_held_out_sums_are_exact_squared_errors_of_the_model_before_the_step() {
    let model = Model::from_weights(Shape { dim: 3, hidden: 0 }, vec![70_000, -9_000, 12_345, -400]).unwrap();
    let held = seeds(12, 4);
    let sums = heldout_sums::<Toy>(&model, &held, 6_554);
    let (mut score, mut base, mut n) = (0u128, 0u128, 0u32);
    for s in &held {
        let Some((f, y)) = Toy::example(s) else { continue };
        let t = if y { i64::from(u16::MAX) + 1 } else { 0 };
        score += u128::from((model.predict(&f) - t).unsigned_abs()).pow(2);
        base += u128::from((6_554 - t).unsigned_abs()).pow(2);
        n += 1;
    }
    assert_eq!((sums.score_num, sums.baseline_num, sums.n), (score, base, n));
    // The Brier sum of the crate agrees on the same examples.
    let set: Vec<(Vec<i32>, bool)> = held.iter().filter_map(Toy::example).collect();
    assert_eq!(sums.score_num, model.brier(&set));
}

#[test]
fn every_ai_table_has_a_task_that_fits_its_model() {
    assert_eq!(AI_TABLES.len(), 5);
    for (id, dim) in AI_TABLES {
        assert_eq!(task_dim(id, TASK_VERSION), Some(dim));
        assert_eq!(task_dim(id, TASK_VERSION_REAL + 1), None);
        assert_eq!(task_dim(id, TASK_VERSION_REAL), crate::real::real_dim(id));
        let seed = tagged_hash("test/example", &id.to_le_bytes());
        let (features, _) = example_for_table(id, &seed).unwrap_or_else(|| panic!("table {id}: a run failed"));
        assert_eq!(features.len(), dim);
        // A model of another input size is refused, a wrong task version too.
        let wrong = initial_model(id, dim + 1, 0);
        let step = Step { model: &wrong, train: &[seed], heldout: &[], lr: 1, clip: 1, baseline_q16: 0 };
        assert!(step_for_table(id, TASK_VERSION, &step).is_none());
        let ok = initial_model(id, dim, 0);
        let step = Step { model: &ok, ..step };
        assert!(step_for_table(id, TASK_VERSION, &step).is_some());
        assert!(step_for_table(id, TASK_VERSION + 1, &step).is_none());
    }
    let step = Step { model: &initial_model(1, 3, 0), train: &[], heldout: &[], lr: 1, clip: 1, baseline_q16: 0 };
    assert!(step_for_table(1, TASK_VERSION, &step).is_none());
}

#[test]
fn the_initial_weights_come_from_a_fixed_seed_per_table() {
    for (id, dim) in AI_TABLES {
        assert_eq!(initial_model(id, dim, 8), initial_model(id, dim, 8));
        assert_ne!(initial_model(id, dim, 8).weights(), initial_model(id ^ 1, dim, 8).weights());
        assert!(initial_model(id, dim, 0).weights().iter().all(|w| *w == 0));
    }
}

/// The values committed in `golden/train-v1.json` are what this build computes. In a debug build (the simulators are slow there) the first
/// 32 examples and the first step are checked; a release build checks every one of them.
#[test]
fn golden_vectors_match() {
    let file: serde_json::Value = serde_json::from_str(include_str!("../golden/train-v1.json")).unwrap();
    assert_eq!(file["format"], "swanomaly-train-golden-v1");
    assert_eq!(file["task_version"], TASK_VERSION);
    let tables = file["tables"].as_array().unwrap();
    assert_eq!(tables.len(), AI_TABLES.len());
    let (examples, steps) = if cfg!(debug_assertions) { (32, 1) } else { (EXAMPLES, STEPS) };
    for (entry, (id, _)) in tables.iter().zip(AI_TABLES) {
        // The file itself is complete whatever the build checks.
        assert_eq!(entry["heldout"].as_array().unwrap().len(), golden::H * STEPS, "table {id}: held-out examples");
        assert_eq!(entry["table_id"], id);
        assert!(entry["examples"].as_array().unwrap().len() >= 200, "table {id}: fewer than 200 examples");
        for layout in entry["layouts"].as_array().unwrap() {
            assert_eq!(layout["steps"].as_array().unwrap().len(), STEPS, "table {id}: steps");
        }
        let fresh: serde_json::Value =
            serde_json::from_str(&golden::table_vector(id, examples, steps).unwrap().to_json()).unwrap();
        assert_eq!(
            fresh["examples"].as_array().unwrap()[..],
            entry["examples"].as_array().unwrap()[..examples],
            "table {id}: examples"
        );
        assert_eq!(
            fresh["heldout"].as_array().unwrap()[..],
            entry["heldout"].as_array().unwrap()[..golden::H * steps],
            "table {id}: held-out examples"
        );
        for (a, b) in fresh["layouts"].as_array().unwrap().iter().zip(entry["layouts"].as_array().unwrap()) {
            assert_eq!(a["hidden"], b["hidden"]);
            assert_eq!(a["initial_hash"], b["initial_hash"]);
            assert_eq!(
                a["steps"].as_array().unwrap()[..],
                b["steps"].as_array().unwrap()[..steps],
                "table {id}: steps"
            );
            if steps == STEPS {
                assert_eq!(a["final_weights"], b["final_weights"]);
            }
        }
    }
}
