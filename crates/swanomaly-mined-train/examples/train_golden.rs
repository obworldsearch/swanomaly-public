//! Writes the golden vectors of the training step (ADR 0142): `train_golden [output.json]`, by default
//! `crates/swanomaly-mined-train/golden/train-v1.json`. The test `golden_vectors_match` recomputes them and compares.
//!
//! The vectors are produced by the code a node runs. Regenerate them only on purpose: a change means a change of consensus.
#![allow(clippy::print_stdout, clippy::expect_used, reason = "a generator tool")]

use swanomaly_mined_train::chain::{AI_TABLES, TASK_VERSION};
use swanomaly_mined_train::golden::{BASELINE, CLIP, EXAMPLES, H, K, LR, STEPS, table_vector};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "crates/swanomaly-mined-train/golden/train-v1.json".into());
    let tables: Vec<String> = AI_TABLES
        .iter()
        .map(|(id, _)| {
            let t = table_vector(*id, EXAMPLES, STEPS).expect("an AI table has vectors");
            println!("table {id}: {} examples, {} steps per layout", t.examples.len(), STEPS);
            t.to_json()
        })
        .collect();
    let doc = format!(
        concat!(
            "{{\"format\":\"swanomaly-train-golden-v1\",\"task_version\":{},",
            "\"train_seed\":\"H(swanomaly/v1/golden-train, table_id u32 LE || i u32 LE)\",",
            "\"heldout_seed\":\"H(swanomaly/v1/golden-heldout, table_id u32 LE || j u32 LE)\",",
            "\"step_s\":\"train seeds 32s..32s+32, held-out seeds 8s..8s+8\",",
            "\"k\":{},\"h\":{},\"lr_q16\":{},\"clip\":{},\"baseline_q16\":{},\n\"tables\":[\n{}\n]}}\n"
        ),
        TASK_VERSION,
        K,
        H,
        LR,
        CLIP,
        BASELINE,
        tables.join(",\n")
    );
    std::fs::write(&path, doc).expect("write the golden file");
    println!("written {path}");
}
