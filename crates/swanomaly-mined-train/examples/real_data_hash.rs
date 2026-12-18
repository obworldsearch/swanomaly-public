//! Prints the pin of every dataset file of a directory (`cargo run -p swanomaly-mined-train --example real_data_hash -- <dir>`): table id,
//! features, records, and the hash as the Rust array that goes into `real::PINNED`. Reads every `*.rds` file; writes nothing.

#![allow(clippy::print_stdout, clippy::expect_used, reason = "a private tool that prints the pins")]

use swanomaly_mined_train::real::Dataset;

fn main() {
    let dir = std::env::args().nth(1).expect("usage: real_data_hash <dir>");
    let mut files: Vec<_> =
        std::fs::read_dir(&dir).expect("directory").filter_map(Result::ok).map(|e| e.path()).collect();
    files.sort();
    for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "rds")) {
        let bytes = std::fs::read(path).expect("file");
        let ds = Dataset::parse(&bytes).expect("a valid RDS1 file");
        let hex: Vec<String> = ds.hash().iter().map(|b| format!("0x{b:02x}")).collect();
        println!(
            "{} table {} dim {} train {} held {}\n    hash: [{}]",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            ds.table_id(),
            ds.dim(),
            ds.train_len(),
            ds.held_len(),
            hex.join(", ")
        );
    }
}
