//! Writes simulator examples of one level task in the data-file format (`RDS1`), for the off-consensus training hub.
//!
//! `cargo run --release -p swanomaly-mined-train --example level_export -- <table id> <train> <held> <out.rds>`
//!
//! The inputs are the three values of the task (running statistic over the level, its square, a constant), the label is whether the run
//! reaches the level. Seeds come from a fixed tag, the table and the index, so a file can be rebuilt bit for bit.

#![allow(
    clippy::expect_used,
    reason = "a developer tool run by hand: a bad argument or file stops it with its message"
)]

use std::io::Write as _;

use swanomaly_mined_train::tables::{LEVEL_DIM, level_example};
use swanomaly_primitives::hash::tagged_hash_parts;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [table, train, held, out] = args.as_slice() else {
        eprintln!("usage: level_export <table id> <train> <held> <out.rds>");
        std::process::exit(2);
    };
    let table: u32 = table.parse().expect("table id");
    let train: u32 = train.parse().expect("number of training records");
    let held: u32 = held.parse().expect("number of held-out records");

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RDS1");
    bytes.extend_from_slice(&table.to_le_bytes());
    bytes.extend_from_slice(&u16::try_from(LEVEL_DIM).expect("dim").to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&train.to_le_bytes());
    bytes.extend_from_slice(&held.to_le_bytes());
    for i in 0..u64::from(train) + u64::from(held) {
        let seed = tagged_hash_parts("swanomaly/v1/hub/level-seed", &[&table.to_le_bytes(), &i.to_le_bytes()]);
        let (features, positive) = level_example(table, &seed).expect("a level task table and a run that completes");
        for f in features {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        bytes.push(u8::from(positive));
    }
    let mut file = std::fs::File::create(out).expect("create the output file");
    file.write_all(&bytes).expect("write");
    println!("{out}: table {table}, {train} training and {held} held-out records, {} bytes", bytes.len());
}
