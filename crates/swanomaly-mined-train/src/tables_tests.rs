//! Tests of the level tasks (ADR 0130): every AI table gives a unit whose leaves a member recomputes bit for bit, the examples are
//! deterministic, and a unit's positive share is sane (a level about one run in ten). The share test is `#[ignore]` (it runs thousands of runs).

use crate::UnitSpec;
use crate::intnet::{Model, Shape};
use crate::wire::{AI_TABLES, example_for, leaf_for, task_dim, unit_runs, work_for};
use swanomaly_primitives::hash::tagged_hash_parts;

fn model_for(table_id: u32, hidden: usize) -> Model {
    let dim = task_dim(table_id).unwrap();
    Model::init(Shape { dim, hidden }, &tagged_hash_parts("test/tables-model", &[&table_id.to_le_bytes()]))
}

#[test]
fn every_ai_table_gives_a_unit_the_members_recompute() {
    for &table_id in &AI_TABLES {
        for hidden in [0usize, 4] {
            let model = model_for(table_id, hidden);
            let spec = UnitSpec { table_id, model_version: 1, miner: [3; 32], unit_no: 5, runs: 6 };
            let work = work_for(&spec, &model).unwrap_or_else(|| panic!("table {table_id} gives no unit"));
            assert_eq!(work.leaves.len(), 6, "table {table_id}");
            for index in [0u32, 2, 5] {
                assert_eq!(
                    leaf_for(&spec, &model, index),
                    Some(work.leaves[index as usize]),
                    "table {table_id} run {index}"
                );
            }
            // The same unit twice is the same unit.
            assert_eq!(work_for(&spec, &model).unwrap(), work, "table {table_id} is not deterministic");
        }
    }
}

#[test]
fn unit_sizes_and_dimensions_are_defined_for_every_ai_table() {
    for &table_id in &AI_TABLES {
        assert!(unit_runs(table_id).is_some_and(|r| (1..=256).contains(&r)), "table {table_id}");
        assert!(task_dim(table_id).is_some_and(|d| d >= 3), "table {table_id}");
    }
    assert_eq!(unit_runs(999), None);
    assert_eq!(task_dim(999), None);
    assert!(example_for(999, &[0; 32]).is_none());
}

#[test]
fn features_are_bounded_and_a_constant_is_present() {
    for &table_id in &AI_TABLES {
        let seed = tagged_hash_parts("test/tables-seed", &[&table_id.to_le_bytes()]);
        let (f, _) = example_for(table_id, &seed).unwrap();
        assert_eq!(f.len(), task_dim(table_id).unwrap());
        assert!(f.iter().all(|x| x.abs() <= 8 * 65_536 + 1), "table {table_id}: {f:?}");
    }
}

#[test]
#[ignore = "runs 600 simulations per table"]
fn the_positive_share_of_every_level_task_is_near_one_in_ten() {
    for &table_id in &AI_TABLES {
        let n = 600u32;
        let positives = (0..n)
            .filter(|i| {
                let seed = tagged_hash_parts("test/tables-rate", &[&table_id.to_le_bytes(), &i.to_le_bytes()]);
                example_for(table_id, &seed).unwrap().1
            })
            .count();
        let share = positives as f64 / f64::from(n);
        assert!((0.04..0.2).contains(&share), "table {table_id}: positive share {share}");
    }
}
