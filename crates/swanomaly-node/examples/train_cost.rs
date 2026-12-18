//! Measures what one training step of a block costs (ADR 0142): `train_cost [steps]` runs `steps` consecutive steps (K = 32 training
//! seeds, H = 8 held-out seeds, the default logistic model) per AI table with the node's own trainer and prints the milliseconds per step
//! and the number of runs that completed. Release build only: the simulators are 20 to 50 times slower in debug.
#![allow(clippy::print_stdout, clippy::expect_used, reason = "a measurement tool")]

use std::time::Instant;

use swanomaly_node::train::{ReferenceTrainer, default_training};
use swanomaly_state::train::{ModelTrainer, TrainRequest, heldout_seed, train_seed};

fn main() {
    let steps: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    println!("table_id,dim,steps,mean_ms,min_ms,max_ms,heldout_scored_total");
    for m in default_training(0, |_| true).models {
        let mut weights = m.weights.clone();
        let (mut total, mut min, mut max, mut scored) = (0u128, u128::MAX, 0u128, 0u64);
        for s in 0..steps {
            let h = 720 + s;
            let parent = [u8::try_from(s % 251).unwrap_or(0); 32];
            let train: Vec<_> = (0..u32::from(m.params.k)).map(|i| train_seed(&parent, h, m.table_id, i)).collect();
            let held: Vec<_> = (0..u32::from(m.params.h)).map(|j| heldout_seed(&[9u8; 32], h, m.table_id, j)).collect();
            let request = TrainRequest {
                table_id: m.table_id,
                task_version: m.task_version,
                dim: m.dim,
                hidden: m.hidden,
                weights: &weights,
                params: &m.params,
                train_seeds: &train,
                heldout_seeds: &held,
                data_hash: None,
            };
            let start = Instant::now();
            let out = ReferenceTrainer.train(&request).expect("the reference trainer trains an AI table");
            let us = start.elapsed().as_micros();
            total += us;
            min = min.min(us);
            max = max.max(us);
            scored += u64::from(out.heldout.n);
            weights = out.weights;
        }
        let ms = |us: u128| format!("{}.{:03}", us / 1_000, us % 1_000);
        let mean = total / u128::from(steps.max(1));
        println!("{},{},{},{},{},{},{}", m.table_id, m.dim, steps, ms(mean), ms(min), ms(max), scored);
    }
}
