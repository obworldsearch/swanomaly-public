//! Tests of the real-data tasks (ADR 0146) on a small synthetic file, and, when the real files are present, a learning check on them.

use std::fmt::Write as _;

use swanomaly_primitives::hash::tagged_hash;

use crate::chain::{Step, TASK_VERSION_REAL, initial_model, step_for_table, task_dim};
use crate::intnet::{Model, ONE, Shape};
use crate::real::{
    Dataset, HASH_TAG, MAGIC, PINNED, PLACEHOLDER_TESS_HASH, RealDataError, TESS_HASH, TESS_TABLE, install,
    install_dir, install_tables, installed, step_with,
};

/// A file of `dim` = 2 features whose label is "first feature above zero"; training records first, held-out records after.
fn synthetic(n_train: u32, n_held: u32) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&9_999u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&n_train.to_le_bytes());
    out.extend_from_slice(&n_held.to_le_bytes());
    let mut x: u64 = 12_345;
    for _ in 0..(n_train + n_held) {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let a = i32::try_from((x >> 40) % 16_001).unwrap_or(0) - 8_000; // about -0.12 .. 0.12 in Q16
        let a = a * 8; // -0.98 .. 0.98
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let b = i32::try_from((x >> 40) % 16_001).unwrap_or(0) - 8_000;
        out.extend_from_slice(&a.to_le_bytes());
        out.extend_from_slice(&b.to_le_bytes());
        out.push(u8::from(a > 0));
    }
    out
}

fn seeds(tag: u8, n: usize) -> Vec<[u8; 32]> {
    (0..n)
        .map(|i| tagged_hash("test/real", &[tag, u8::try_from(i % 256).unwrap(), u8::try_from(i / 256).unwrap()]))
        .collect()
}

#[test]
fn parsing_rejects_a_bad_file() {
    let good = synthetic(10, 5);
    assert!(Dataset::parse(&good).is_ok());
    let mut bad = good.clone();
    bad[0] = b'X';
    assert_eq!(Dataset::parse(&bad), Err(RealDataError::Malformed));
    assert_eq!(Dataset::parse(&good[..good.len() - 1]), Err(RealDataError::Malformed));
    let mut longer = good.clone();
    longer.push(0);
    assert_eq!(Dataset::parse(&longer), Err(RealDataError::Malformed));
    let mut label = good.clone();
    let last = label.len() - 1;
    label[last] = 2;
    assert_eq!(Dataset::parse(&label), Err(RealDataError::Malformed));
    assert_eq!(Dataset::parse(&synthetic(10, 0)), Err(RealDataError::Empty));
    assert_eq!(Dataset::parse(&[]), Err(RealDataError::Malformed));
}

#[test]
fn the_hash_is_the_pinned_construction() {
    let bytes = synthetic(10, 5);
    assert_eq!(Dataset::parse(&bytes).map(|d| d.hash()), Ok(tagged_hash(HASH_TAG, &bytes)));
}

#[test]
fn training_seeds_read_the_training_part_and_held_out_seeds_the_held_out_part() {
    let ds = Dataset::parse(&synthetic(300, 100)).unwrap();
    let (n_train, n_held) = (ds.train_len(), ds.held_len());
    assert_eq!((n_train, n_held, ds.dim()), (300, 100, 2));
    let mut train_idx = std::collections::HashSet::new();
    for s in seeds(1, 2_000) {
        // a training example must equal one of the first 300 records and a held-out one one of the last 100
        let t = ds.train_example(&s);
        let h = ds.held_example(&s);
        train_idx.insert(t.0.clone());
        assert_eq!(t, ds.train_example(&s));
        assert_eq!(h, ds.held_example(&s));
        assert_eq!(t.1, t.0[0] > 0);
    }
    assert!(train_idx.len() > 200 && train_idx.len() <= 300);
    // the two parts never share a record
    let held_set: std::collections::HashSet<Vec<i32>> = seeds(2, 2_000).iter().map(|s| ds.held_example(s).0).collect();
    assert!(held_set.is_disjoint(&train_idx));
}

#[test]
fn a_step_is_deterministic_and_learns_a_separable_task() {
    let ds = Dataset::parse(&synthetic(400, 200)).unwrap();
    let mut model = Model::init(Shape { dim: 2, hidden: 0 }, &[0; 32]);
    let first = {
        let (t, h) = (seeds(3, 32), seeds(4, 8));
        let step = Step { model: &model, train: &t, heldout: &h, lr: 32_768, clip: 262_144, baseline_q16: 6_554 };
        let again = step_with(&ds, &step).unwrap();
        assert_eq!(again, step_with(&ds, &step).unwrap());
        again.1
    };
    assert_eq!(first.n, 8);
    let (mut score, mut base) = (0u128, 0u128);
    for round in 0..120u8 {
        let t = seeds(10 + round, 32);
        let h = seeds(200, 8);
        let step = Step { model: &model, train: &t, heldout: &h, lr: 32_768, clip: 262_144, baseline_q16: 6_554 };
        let (next, scored) = step_with(&ds, &step).unwrap();
        model = next;
        if round >= 100 {
            score += scored.score_num;
            base += scored.baseline_num;
        }
    }
    assert!(score < base, "the model must beat the constant on a separable task: {score} against {base}");
    // the model's output is a Q16 probability
    assert!((0..=ONE).contains(&model.predict(&[40_000, 0])));
    assert!(model.predict(&[40_000, 0]) > model.predict(&[-40_000, 0]));
}

#[test]
fn a_model_of_the_wrong_size_does_not_fit() {
    let ds = Dataset::parse(&synthetic(10, 5)).unwrap();
    let model = Model::init(Shape { dim: 3, hidden: 0 }, &[0; 32]);
    let (t, h) = (seeds(1, 2), seeds(2, 2));
    let step = Step { model: &model, train: &t, heldout: &h, lr: 1, clip: 1, baseline_q16: 6_554 };
    assert!(step_with(&ds, &step).is_none());
}

#[test]
fn a_file_with_another_hash_is_refused_and_a_missing_file_fails_the_step() {
    // the synthetic file is for table 9,999, which has no real-data task
    assert_eq!(install(Dataset::parse(&synthetic(10, 5)).unwrap()), Err(RealDataError::NoTask));
    // a file of a real-data table with the wrong hash
    let mut bytes = synthetic(10, 5);
    bytes[4..8].copy_from_slice(&9_001u32.to_le_bytes());
    bytes[8..10].copy_from_slice(&5u16.to_le_bytes());
    let bytes5: Vec<u8> = {
        let mut out = bytes[..20].to_vec();
        for _ in 0..15 {
            out.extend_from_slice(&[0; 20]);
            out.push(0);
        }
        out
    };
    assert_eq!(install(Dataset::parse(&bytes5).unwrap()), Err(RealDataError::WrongHash));
    // a table without an installed file: the block cannot be validated, so the step is None (never a silent skip)
    let model = Model::init(Shape { dim: 5, hidden: 0 }, &[0; 32]);
    let (t, h) = (seeds(1, 2), seeds(2, 2));
    let step = Step { model: &model, train: &t, heldout: &h, lr: 1, clip: 1, baseline_q16: 6_554 };
    if installed(9_001).is_none() {
        assert!(step_for_table(9_001, TASK_VERSION_REAL, &step).is_none());
    }
    assert_eq!(task_dim(9_001, TASK_VERSION_REAL), Some(5));
    assert_eq!(task_dim(14_001, TASK_VERSION_REAL), None);
    // ADR 0166: nine pinned files (SWX-04 carries the Kepler task); ADR 0172 adds the row of SPA-10.
    assert_eq!(PINNED.len(), 10);
}

/// ADR 0172: the committed synthetic placeholder (64 features) is no longer the file the row of SPA-10 pins, so it is refused; the integer
/// model still learns the placeholder rule from it. A score on synthetic data says nothing about any star.
#[test]
fn the_placeholder_file_of_the_training_only_table_is_refused_and_is_learnable() {
    let bytes: &[u8] = include_bytes!("../testdata/PLACEHOLDER-synthetic-tess-8010.rds");
    let ds = Dataset::parse(bytes).unwrap();
    assert_eq!((ds.table_id(), ds.dim(), ds.train_len(), ds.held_len()), (TESS_TABLE, 64, 800, 300));
    assert_eq!(ds.hash(), PLACEHOLDER_TESS_HASH);
    // The pinned file is the real one: the placeholder is refused.
    assert_eq!(install(ds.clone()), Err(RealDataError::WrongHash));
    assert_ne!(ds.hash(), TESS_HASH);
    assert_eq!(task_dim(TESS_TABLE, TASK_VERSION_REAL), Some(64));
    // Logistic: a hidden layer overfits this small set within a few hundred steps (ADR 0172, the long-run study).
    let mut model = initial_model(TESS_TABLE, 64, 0);
    let brier = |m: &Model| -> u128 {
        (0..ds.held_len())
            .map(|i| {
                let (f, y) = ds.held_example_at(i);
                u128::from((m.predict(&f) - if y { ONE } else { 0 }).unsigned_abs()).pow(2)
            })
            .sum()
    };
    let before = brier(&model);
    for round in 0..2_000u32 {
        let t: Vec<[u8; 32]> = (0..32u32)
            .map(|i| tagged_hash("test/tess", &[&round.to_le_bytes()[..], &i.to_le_bytes()[..]].concat()))
            .collect();
        let step = Step { model: &model, train: &t, heldout: &[], lr: 32_768, clip: 262_144, baseline_q16: 0 };
        model = step_with(&ds, &step).unwrap().0;
    }
    assert!(brier(&model) * 4 < before * 3, "{} {before}", brier(&model));
}

/// With the real files (`SWANOMALY_REAL_DATA_DIR`, files named `<table id>.rds`): the hashes match the pins, and a logistic model trained
/// by the step loop is scored on the held-out part against the constant baseline. Prints the table; asserts only that the files install.
#[test]
#[ignore = "needs the real files: SWANOMALY_REAL_DATA_DIR=<dir> cargo test -p swanomaly-mined-train real_files -- --ignored --nocapture"]
fn real_files_install_and_train() {
    let dir = std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR");
    install_dir(std::path::Path::new(&dir)).expect("the pinned files");
    for p in &PINNED {
        // ADR 0172: the file of SPA-10 is optional (a genesis without that table has no use for it).
        if p.table_id == TESS_TABLE && installed(p.table_id).is_none() {
            continue;
        }
        let ds = installed(p.table_id).unwrap();
        let mut model = Model::init(Shape { dim: p.dim, hidden: 0 }, &[0; 32]);
        let rounds = 4_000u32;
        for round in 0..rounds {
            let t: Vec<[u8; 32]> = (0..32u32)
                .map(|i| tagged_hash("bench/train", &[&round.to_le_bytes()[..], &i.to_le_bytes()[..]].concat()))
                .collect();
            let h: Vec<[u8; 32]> = (0..8u32)
                .map(|i| tagged_hash("bench/held", &[&round.to_le_bytes()[..], &i.to_le_bytes()[..]].concat()))
                .collect();
            // the base rate of the file is the constant the model is compared with, as the chain compares with its own baseline
            let step = Step { model: &model, train: &t, heldout: &h, lr: 32_768, clip: 262_144, baseline_q16: 6_554 };
            let (next, scored) = step_with(&ds, &step).unwrap();
            model = next;
            let _ = scored;
        }
        // the final model on every held-out record, against the constant "the training base rate"
        let rate = ds.train_rate_q16();
        let (mut m_num, mut b_num, mut pos) = (0u128, 0u128, 0u64);
        for i in 0..ds.held_len() {
            let (f, y) = ds.held_example_at(i);
            let target = if y { ONE } else { 0 };
            let sq = |p: i64| u128::from((p - target).unsigned_abs()).pow(2);
            m_num += sq(model.predict(&f));
            b_num += sq(rate);
            pos += u64::from(y);
        }
        let n = ds.held_len() as f64;
        let to = |v: u128| v as f64 / n / 4_294_967_296.0;
        println!(
            "table {:>6}: held-out {} records, positive {:.3}, train rate {:.3}; Brier model {:.4}, constant {:.4}, skill {:+.3}",
            p.table_id,
            ds.held_len(),
            pos as f64 / n,
            rate as f64 / 65_536.0,
            to(m_num),
            to(b_num),
            1.0 - to(m_num) / to(b_num)
        );
    }
}

/// One line per table: the digest of 256 training and 256 held-out records drawn by fixed seeds, and the hash of the weights after each of
/// 8 consecutive steps (32 training and 8 held-out seeds a step, the chain's default parameters). Platform-independent integers only.
/// `hidden` 0 is the logistic model of the genesis default (zero weights); above 0 the network layout from the chain's initial weights.
fn golden_lines(hidden: usize) -> String {
    use swanomaly_primitives::hash::tagged_hash_parts;
    let mut out = String::new();
    for p in &PINNED {
        // ADR 0172: the file of SPA-10 has no golden vector yet (it is never mined, so no miner engine computes it).
        if p.table_id == TESS_TABLE {
            continue;
        }
        let ds = installed(p.table_id).expect("installed");
        let mut acc: Vec<u8> = Vec::new();
        for i in 0..256u32 {
            let seed =
                tagged_hash("golden/real/example", &[&p.table_id.to_le_bytes()[..], &i.to_le_bytes()[..]].concat());
            for (f, y) in [ds.train_example(&seed), ds.held_example(&seed)] {
                for v in f {
                    acc.extend_from_slice(&v.to_le_bytes());
                }
                acc.push(u8::from(y));
            }
        }
        let examples = tagged_hash_parts("golden/real/examples", &[&acc]);
        let mut model = if hidden == 0 {
            Model::init(Shape { dim: p.dim, hidden: 0 }, &[0; 32])
        } else {
            initial_model(p.table_id, p.dim, hidden)
        };
        let mut weights = Vec::new();
        for round in 0..8u32 {
            let make = |tag: &str, n: u32| -> Vec<[u8; 32]> {
                (0..n)
                    .map(|i| {
                        tagged_hash(
                            tag,
                            &[&p.table_id.to_le_bytes()[..], &round.to_le_bytes()[..], &i.to_le_bytes()[..]].concat(),
                        )
                    })
                    .collect()
            };
            let (t, h) = (make("golden/real/train", 32), make("golden/real/held", 8));
            let step = Step {
                model: &model,
                train: &t,
                heldout: &h,
                lr: 32_768,
                clip: 262_144,
                baseline_q16: ds.train_rate_q16(),
            };
            let (next, scored) = step_with(&ds, &step).unwrap();
            model = next;
            weights.extend_from_slice(&model.hash());
            weights.extend_from_slice(&scored.score_num.to_le_bytes());
        }
        let steps = tagged_hash_parts("golden/real/steps", &[&weights]);
        let _ = writeln!(out, "{} {} {}", p.table_id, hex(&examples), hex(&steps));
    }
    out
}

/// The committed vectors. A test executable that was cross-built (for Windows) cannot find the source folder it was built from: it reads
/// `SWANOMALY_GOLDEN_DIR` (the `golden` folder of a checkout) instead.
fn golden_path(name: &str) -> std::path::PathBuf {
    let dir = std::env::var("SWANOMALY_GOLDEN_DIR").map_or_else(
        |_| std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/golden")),
        std::path::PathBuf::from,
    );
    dir.join(name)
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// With the real files: the draws and the steps match the committed vectors bit for bit (`SWANOMALY_WRITE_GOLDEN=1` rewrites them).
#[test]
#[ignore = "needs the real files: SWANOMALY_REAL_DATA_DIR=<dir> cargo test -p swanomaly-mined-train real_golden -- --ignored"]
fn real_golden_vectors_match() {
    let dir = std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR");
    install_dir(std::path::Path::new(&dir)).expect("the pinned files");
    let got = golden_lines(0);
    let path = golden_path("real-v1.txt");
    if std::env::var("SWANOMALY_WRITE_GOLDEN").is_ok() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(got, std::fs::read_to_string(&path).unwrap(), "the real-data vectors changed");
}

/// The same vectors for a network of 8 hidden units (the layout a genesis may choose per table), from the chain's initial weights.
#[test]
#[ignore = "needs the real files: SWANOMALY_REAL_DATA_DIR=<dir> cargo test -p swanomaly-mined-train real_golden -- --ignored"]
fn real_golden_vectors_of_a_network_match() {
    let dir = std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR");
    install_dir(std::path::Path::new(&dir)).expect("the pinned files");
    let got = golden_lines(8);
    let path = golden_path("real-v1-net8.txt");
    if std::env::var("SWANOMALY_WRITE_GOLDEN").is_ok() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(got, std::fs::read_to_string(&path).unwrap(), "the real-data network vectors changed");
}

#[test]
fn only_the_files_of_the_tables_asked_for_are_required() {
    let dir = std::env::temp_dir().join(format!("real-tables-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // No table: nothing is required, whatever the directory holds.
    std::fs::write(dir.join("4001.rds"), b"not read").unwrap();
    assert_eq!(install_tables(&dir, &[]), Ok(()));
    // A table asked for without its file, with another table's file, or with a file that is not the pinned one, is refused.
    assert!(install_tables(&dir, &[9_001]).unwrap_err().contains("9001.rds"));
    std::fs::write(dir.join("9001.rds"), synthetic(10, 5)).unwrap();
    assert!(install_tables(&dir, &[9_001]).unwrap_err().contains("WrongTable"));
    let mut same_table = synthetic(10, 5);
    same_table[4..8].copy_from_slice(&9_001u32.to_le_bytes());
    std::fs::write(dir.join("9001.rds"), same_table).unwrap();
    assert!(install_tables(&dir, &[9_001]).unwrap_err().contains("WrongTable"), "two features, the table has five");
    assert!(install_tables(&dir, &[1]).unwrap_err().contains("NoTask"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With the real files: a directory holding the launch tables only is enough.
#[test]
#[ignore = "needs the real files: SWANOMALY_REAL_DATA_DIR=<dir> cargo test -p swanomaly-mined-train -- --ignored"]
fn the_launch_files_alone_install() {
    let source = std::path::PathBuf::from(std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR"));
    let dir = std::env::temp_dir().join(format!("real-launch-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let launch = [1_003, 1_004, 8_006, 9_001, 9_004, 15_001, 23_012];
    for t in launch {
        std::fs::copy(source.join(format!("{t}.rds")), dir.join(format!("{t}.rds"))).unwrap();
    }
    assert_eq!(install_tables(&dir, &launch), Ok(()));
    assert!(launch.iter().all(|t| installed(*t).is_some()));
    std::fs::remove_dir_all(&dir).unwrap();
}
