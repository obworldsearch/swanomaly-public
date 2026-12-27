//! Research harness of an internal working paper (and its amendment 1): what the chain's integer model learns from the
//! real-data files of ADR 0146, on records it was never trained on. Every training step is the consensus step (`real::step_with`, or
//! `chain::train_step_with` on a prefix of the training part for the selection runs); this file only adds the loops, the histories, the
//! metrics and the printing. Floating point appears only in the metrics and the printing.
//!
//! `real_protocol <data-dir> [out-file]` (private platform only; prints markdown, decides nothing, changes no file).
//! With `REAL_PROTOCOL_FILE` (one unpinned file) `REAL_PROTOCOL_PREDS=<file>` also writes the per-record predictions of the selected
//! configuration (format in `write_predictions`), read by `examples/real_paired.rs`: research only, no consensus path, same numbers.

#![allow(
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    reason = "a private measurement harness"
)]

use std::fmt::Write as _;

use swanomaly_mined_train::chain::{Step, initial_model, train_step_with};
use swanomaly_mined_train::intnet::{Model, ONE};
use swanomaly_mined_train::real::{Dataset, install_dir, installed, step_with};
use swanomaly_primitives::hash::{Hash, tagged_hash, tagged_hash_parts};

const TABLES: [(u32, &str); 7] = [
    (9_001, "SWX-01"),
    (1_004, "ATM-04"),
    (1_003, "ATM-03"),
    (15_001, "FIN-01"),
    (23_012, "PHY-12"),
    (4_001, "OCE-01"),
    (8_002, "SPA-02"),
];
const HIDDEN: [usize; 4] = [0, 4, 8, 16];
/// Learning rates in the order of simplicity of the protocol: the default first.
const LRS: [i64; 3] = [32_768, 16_384, 65_536];
const CHECKPOINTS: [usize; 5] = [90, 630, 2_700, 4_000, 16_000];
const HISTORIES: u64 = 5;
const BLOCKS: usize = 100;
const CLIP: i64 = 262_144;
/// Training seeds per step: 32 (the genesis default) unless `REAL_PROTOCOL_K` says otherwise (amendment 2).
fn k() -> u32 {
    static K: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *K.get_or_init(|| std::env::var("REAL_PROTOCOL_K").ok().and_then(|v| v.parse().ok()).unwrap_or(32))
}
type Rec = (Vec<i32>, bool);

#[derive(Clone, Copy)]
struct Cfg {
    hidden: usize,
    lr: i64,
}

impl Cfg {
    fn name(self) -> String {
        format!(
            "h{} lr{}",
            self.hidden,
            match self.lr {
                16_384 => "0.25",
                32_768 => "0.5",
                _ => "1.0",
            }
        )
    }
}

fn configs() -> Vec<Cfg> {
    // simplicity order: hidden 0 before 4 before 8 before 16, then lr 0.5, 0.25, 1.0
    HIDDEN.iter().flat_map(|&hidden| LRS.iter().map(move |&lr| Cfg { hidden, lr })).collect()
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The training seeds of step `step` (0-based) of history `history`: the chain's formula on a parent hash derived from the history.
/// History 0 is the seed scheme of the first measurement (`bench/train`), a reproduction check only.
fn train_seeds(history: u64, step: usize, table: u32) -> Vec<Hash> {
    if history == 0 {
        let round = step as u32;
        return (0..k())
            .map(|i| tagged_hash("bench/train", &[&round.to_le_bytes()[..], &i.to_le_bytes()[..]].concat()))
            .collect();
    }
    let parent = tagged_hash_parts("protocol/parent", &[&history.to_le_bytes(), &(step as u64).to_le_bytes()]);
    (0..k())
        .map(|i| {
            tagged_hash_parts(
                "swanomaly/v1/train",
                &[&parent, &(step as u64).to_le_bytes(), &table.to_le_bytes(), &i.to_le_bytes()],
            )
        })
        .collect()
}

fn pick(seed: &Hash, n: usize) -> usize {
    let v = u64::from_le_bytes([seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7]]);
    (v % n as u64) as usize
}

/// Where the training records of a run come from.
enum Source<'a> {
    /// The chain's rule: the whole training part, through `real::step_with`.
    Chain(&'a Dataset),
    /// The selection runs: the first `n` records of the training part.
    Prefix(&'a [Rec], usize),
}

/// Trains one configuration along one history, calling `at(step count, model)` at each checkpoint up to `max_steps`.
fn train_run(
    source: &Source<'_>,
    table: u32,
    dim: usize,
    cfg: Cfg,
    history: u64,
    schedule: bool,
    max_steps: usize,
    mut at: impl FnMut(usize, &Model),
) {
    let mut model = initial_model(table, dim, cfg.hidden);
    for step in 0..max_steps {
        let lr = if schedule { cfg.lr >> (step / 1_000).min(4) } else { cfg.lr };
        let seeds = train_seeds(history, step, table);
        model = match source {
            Source::Chain(ds) => {
                let s = Step { model: &model, train: &seeds, heldout: &[], lr, clip: CLIP, baseline_q16: 0 };
                step_with(ds, &s).expect("the model fits the file").0
            }
            Source::Prefix(records, n) => {
                train_step_with(&model, &seeds, lr, CLIP, &|s| Some(records[pick(s, *n)].clone())).0
            }
        };
        if CHECKPOINTS.contains(&(step + 1)) || step + 1 == max_steps {
            at(step + 1, &model);
        }
    }
}

struct Eval {
    m: u128,
    c: u128,
    /// squared errors of the constant "the held-out base rate"
    ch: u128,
    auc: f64,
    blocks: Vec<(u128, u128)>,
}

fn sq(p: i64, y: bool) -> u128 {
    let e = u128::from((p - if y { ONE } else { 0 }).unsigned_abs());
    e * e
}

fn skill(m: u128, c: u128) -> f64 {
    1.0 - m as f64 / c as f64
}

fn evaluate(model: &Model, recs: &[Rec], rate_q16: i64) -> Eval {
    let n = recs.len();
    let pos = recs.iter().filter(|r| r.1).count() as u64;
    let held_rate = i64::try_from(pos * 65_536 / n as u64).unwrap_or(0);
    let (mut m, mut c, mut ch) = (0u128, 0u128, 0u128);
    let mut blocks = vec![(0u128, 0u128); BLOCKS];
    let mut preds: Vec<(i64, bool)> = Vec::with_capacity(n);
    for (i, (f, y)) in recs.iter().enumerate() {
        let p = model.predict(f);
        let (em, ec) = (sq(p, *y), sq(rate_q16, *y));
        m += em;
        c += ec;
        ch += sq(held_rate, *y);
        let b = i * BLOCKS / n;
        blocks[b].0 += em;
        blocks[b].1 += ec;
        preds.push((p, *y));
    }
    preds.sort_unstable_by_key(|x| x.0);
    let (npos, nneg) = (pos as f64, (n as u64 - pos) as f64);
    let mut rank_sum = 0.0;
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j < n && preds[j].0 == preds[i].0 {
            j += 1;
        }
        let avg_rank = (i + 1 + j) as f64 / 2.0; // ranks i+1 ..= j
        rank_sum += avg_rank * preds[i..j].iter().filter(|x| x.1).count() as f64;
        i = j;
    }
    let auc =
        if pos == 0 || pos as usize == n { f64::NAN } else { (rank_sum - npos * (npos + 1.0) / 2.0) / (npos * nneg) };
    Eval { m, c, ch, auc, blocks }
}

fn rate_of(recs: &[Rec]) -> i64 {
    let pos = recs.iter().filter(|r| r.1).count() as u64;
    i64::try_from(pos * 65_536 / recs.len() as u64).unwrap_or(0)
}

fn mean_min_max(v: &[f64]) -> (f64, f64, f64) {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    (mean, v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max))
}

fn fmt3(t: (f64, f64, f64)) -> String {
    format!("{:+.3} ({:+.3} .. {:+.3})", t.0, t.1, t.2)
}

/// 2.5 % and 97.5 % points of the mean skill over the histories under a block bootstrap with the same blocks for every history.
fn bootstrap(hist: &[&Eval]) -> (f64, f64) {
    let mut state = 1u64;
    let mut means = Vec::with_capacity(1_000);
    for _ in 0..1_000 {
        let idx: Vec<usize> = (0..BLOCKS).map(|_| (splitmix(&mut state) % BLOCKS as u64) as usize).collect();
        let mut total = 0.0;
        for e in hist {
            let (m, c) = idx.iter().fold((0u128, 0u128), |a, &b| (a.0 + e.blocks[b].0, a.1 + e.blocks[b].1));
            total += skill(m, c);
        }
        means.push(total / hist.len() as f64);
    }
    means.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (means[25], means[975])
}

fn fifths(hist: &[&Eval]) -> [f64; 5] {
    let mut out = [0.0; 5];
    for (f, o) in out.iter_mut().enumerate() {
        let mut total = 0.0;
        for e in hist {
            let (m, c) = e.blocks[f * 20..(f + 1) * 20].iter().fold((0u128, 0u128), |a, b| (a.0 + b.0, a.1 + b.1));
            total += skill(m, c);
        }
        *o = total / hist.len() as f64;
    }
    out
}

/// Results of one configuration: for each history, the evaluations at the checkpoints.
type Curve = Vec<Vec<(usize, Eval)>>;

fn held_curve(ds: &Dataset, held: &[Rec], table: u32, cfg: Cfg, schedule: bool, max_steps: usize) -> Curve {
    let rate = ds.train_rate_q16();
    (1..=HISTORIES)
        .map(|h| {
            let mut evals = Vec::new();
            train_run(&Source::Chain(ds), table, ds.dim(), cfg, h, schedule, max_steps, |s, m| {
                if CHECKPOINTS.contains(&s) {
                    evals.push((s, evaluate(m, held, rate)));
                }
            });
            evals
        })
        .collect()
}

/// The Q16.16 prediction of the model of configuration `cfg` after 4,000 chain steps, for every held-out record, one vector per history.
fn held_predictions(ds: &Dataset, held: &[Rec], table: u32, cfg: Cfg) -> Vec<Vec<i64>> {
    (1..=HISTORIES)
        .map(|h| {
            let mut out = Vec::new();
            train_run(&Source::Chain(ds), table, ds.dim(), cfg, h, false, 4_000, |s, m| {
                if s == 4_000 {
                    out = held.iter().map(|(f, _)| m.predict(f)).collect();
                }
            });
            out
        })
        .collect()
}

/// File "PRD1" (little endian): magic, histories u32, records u32, training base rate Q16 i64, then the records' labels (u8 each), then for
/// each history the predictions (i32 Q16 each). Read by `examples/real_paired.rs`.
fn write_predictions(path: &str, ds: &Dataset, held: &[Rec], preds: &[Vec<i64>]) {
    let mut b = Vec::with_capacity(24 + held.len() * (1 + 4 * preds.len()));
    b.extend_from_slice(b"PRD1");
    b.extend_from_slice(&(preds.len() as u32).to_le_bytes());
    b.extend_from_slice(&(held.len() as u32).to_le_bytes());
    b.extend_from_slice(&ds.train_rate_q16().to_le_bytes());
    b.extend(held.iter().map(|r| u8::from(r.1)));
    for p in preds {
        for &q in p {
            b.extend_from_slice(&i32::try_from(q).expect("a Q16 probability").to_le_bytes());
        }
    }
    std::fs::write(path, b).expect("write the predictions file");
}

fn at(curve: &Curve, steps: usize) -> Vec<&Eval> {
    curve.iter().map(|h| &h.iter().find(|(s, _)| *s == steps).expect("checkpoint").1).collect()
}

fn skills(v: &[&Eval]) -> Vec<f64> {
    v.iter().map(|e| skill(e.m, e.c)).collect()
}

fn run_table(ds: &Dataset, table: u32, name: &str) -> String {
    let started = std::time::Instant::now();
    let train: Vec<Rec> = (0..ds.train_len()).map(|i| ds.train_example_at(i)).collect();
    let held: Vec<Rec> = (0..ds.held_len()).map(|i| ds.held_example_at(i)).collect();
    let dim = ds.dim();
    let n80 = train.len() * 4 / 5;
    let sel_set = &train[n80..];
    let rate80 = rate_of(&train[..n80]);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "### {name} (table {table})\n\nfeatures {dim}; training {} records (positive {:.3}); held-out {} records (positive {:.3}); selection set {} records (the last 20 % of the training part, base rate of the first 80 % {:.3}).\n",
        train.len(),
        ds.train_rate_q16() as f64 / 65_536.0,
        held.len(),
        held.iter().filter(|r| r.1).count() as f64 / held.len() as f64,
        sel_set.len(),
        rate80 as f64 / 65_536.0
    );

    // 1. selection, on the training part only
    let cfgs = configs();
    let mut sel: Vec<(f64, f64, f64)> = Vec::new();
    for &cfg in &cfgs {
        let mut sk = Vec::new();
        for h in 1..=HISTORIES {
            let mut last = None;
            train_run(&Source::Prefix(&train, n80), table, dim, cfg, h, false, 4_000, |s, m| {
                if s == 4_000 {
                    last = Some(evaluate(m, sel_set, rate80));
                }
            });
            let e = last.expect("4000 steps");
            sk.push(skill(e.m, e.c));
        }
        sel.push(mean_min_max(&sk));
    }
    let best = sel.iter().enumerate().max_by(|a, b| a.1.0.partial_cmp(&b.1.0).unwrap()).map(|x| x.0).expect("configs");
    let threshold = sel[best].0 - (sel[best].2 - sel[best].1);
    let chosen = sel.iter().position(|s| s.0 >= threshold).expect("the best one qualifies");
    let _ = writeln!(
        out,
        "Selection (training part only, 4,000 steps, mean (min .. max) over 5 histories of the skill on the selection set):\n"
    );
    let _ = writeln!(out, "| configuration | selection skill |\n| --- | --- |");
    for (c, s) in cfgs.iter().zip(&sel) {
        let _ = writeln!(
            out,
            "| {}{} | {} |",
            c.name(),
            if c.name() == cfgs[chosen].name() { " **selected**" } else { "" },
            fmt3(*s)
        );
    }
    let _ = writeln!(
        out,
        "\nBest by mean: {} ({}); range {:.3}; the simplest configuration within that range of the best is **{}**.\n",
        cfgs[best].name(),
        fmt3(sel[best]),
        sel[best].2 - sel[best].1,
        cfgs[chosen].name()
    );

    // 2. every configuration on the held-out part (chain rule), not used for selection
    let mut curves: Vec<Curve> = Vec::new();
    for &cfg in &cfgs {
        curves.push(held_curve(ds, &held, table, cfg, false, 16_000));
    }
    let _ = writeln!(
        out,
        "Held-out part, chain rule, 4,000 steps, all configurations (**not used for selection**); skill against the training base rate, mean (min .. max) over 5 histories; then skill against the held-out base rate and AUC (mean):\n"
    );
    let _ = writeln!(out, "| configuration | skill | skill vs held-out rate | AUC |\n| --- | --- | --- | --- |");
    for (i, cfg) in cfgs.iter().enumerate() {
        let e = at(&curves[i], 4_000);
        let ms = mean_min_max(&skills(&e));
        let vs_held = e.iter().map(|x| skill(x.m, x.ch)).sum::<f64>() / e.len() as f64;
        let auc = e.iter().map(|x| x.auc).sum::<f64>() / e.len() as f64;
        let _ = writeln!(
            out,
            "| {}{} | {} | {:+.3} | {:.3} |",
            cfg.name(),
            if i == chosen { " **selected**" } else { "" },
            fmt3(ms),
            vs_held,
            auc
        );
    }

    // 3. learning curves of the selected configuration and of the genesis default
    let default_idx = cfgs.iter().position(|c| c.hidden == 0 && c.lr == 32_768).expect("default");
    let mut verdict_line = String::new();
    for (label, idx) in [("selected", chosen), ("genesis default (h0 lr0.5)", default_idx)] {
        if label != "selected" && idx == chosen {
            continue;
        }
        let _ = writeln!(out, "\nLearning curve of the {label} configuration {}:\n", cfgs[idx].name());
        let _ = writeln!(
            out,
            "| steps | skill mean (min .. max) | 95 % block-bootstrap interval of the mean | skill vs held-out rate | AUC | skill by fifth (mean over histories) |\n| --- | --- | --- | --- | --- | --- |"
        );
        for &s in &CHECKPOINTS {
            let e = at(&curves[idx], s);
            let ms = mean_min_max(&skills(&e));
            let (lo, hi) = bootstrap(&e);
            let vs_held = e.iter().map(|x| skill(x.m, x.ch)).sum::<f64>() / e.len() as f64;
            let auc = e.iter().map(|x| x.auc).sum::<f64>() / e.len() as f64;
            let f = fifths(&e);
            let _ = writeln!(
                out,
                "| {s} | {} | {lo:+.3} .. {hi:+.3} | {vs_held:+.3} | {auc:.3} | {:+.3} {:+.3} {:+.3} {:+.3} {:+.3} |",
                fmt3(ms),
                f[0],
                f[1],
                f[2],
                f[3],
                f[4]
            );
            if label == "selected" && s == 4_000 {
                let all_above = skills(&e).iter().all(|&v| v > 0.02);
                let positive_fifths = f.iter().filter(|&&v| v > 0.0).count();
                let learns = all_above && lo > 0.0 && positive_fifths >= 3;
                let no = ms.0 <= 0.0 || (lo <= 0.0 && ms.0 < 0.02);
                let verdict = if learns {
                    "LEARNS"
                } else if no {
                    "NO"
                } else {
                    "WEAK"
                };
                verdict_line = format!(
                    "**Verdict of {name} (selected {}, 4,000 steps): {verdict}** (every history above +0.02: {all_above}; interval lower end {lo:+.3}; fifths positive: {positive_fifths} of 5; mean skill {:+.3}).",
                    cfgs[idx].name(),
                    ms.0
                );
            }
        }
    }

    // 3b. research only, off by default: the per-record predictions of the selected configuration (an internal working paper
    // section 4 and the two protocols of the same date). Nothing above or below depends on it; the printed numbers do not change with it on.
    if let (Ok(path), Ok(_)) = (std::env::var("REAL_PROTOCOL_PREDS"), std::env::var("REAL_PROTOCOL_FILE")) {
        let preds = held_predictions(ds, &held, table, cfgs[chosen]);
        // the skill recomputed from the written predictions must equal the skill of the table above, history by history
        let from_curve = skills(&at(&curves[chosen], 4_000));
        let rate = ds.train_rate_q16();
        let from_preds: Vec<f64> = preds
            .iter()
            .map(|p| {
                let (m, c) =
                    p.iter().zip(&held).fold((0u128, 0u128), |a, (&q, r)| (a.0 + sq(q, r.1), a.1 + sq(rate, r.1)));
                skill(m, c)
            })
            .collect();
        assert!(
            from_curve.iter().zip(&from_preds).all(|(a, b)| a.to_bits() == b.to_bits()),
            "the written predictions do not reproduce the skills of the table"
        );
        write_predictions(&path, ds, &held, &preds);
        let _ = writeln!(
            out,
            "\nPredictions of the selected configuration {} at 4,000 steps written to `{}` (5 histories x {} held-out records); the skills recomputed from them equal the table above bit for bit.\n",
            cfgs[chosen].name(),
            path,
            held.len()
        );
    }

    // 4. the research-only schedule on the selected configuration
    let sched = held_curve(ds, &held, table, cfgs[chosen], true, 16_000);
    let _ = writeln!(
        out,
        "\nResearch, needs an ADR (not part of the chain): learning rate of the selected configuration halved every 1,000 steps down to one sixteenth:\n"
    );
    let _ = writeln!(out, "| steps | skill with the schedule | skill with the constant rate |\n| --- | --- | --- |");
    for s in [4_000, 16_000] {
        let _ = writeln!(
            out,
            "| {s} | {} | {} |",
            fmt3(mean_min_max(&skills(&at(&sched, s)))),
            fmt3(mean_min_max(&skills(&at(&curves[chosen], s))))
        );
    }

    // 5. reproduction of the first measurement: history 0, genesis default, 4,000 steps
    let mut repro = None;
    train_run(&Source::Chain(ds), table, dim, cfgs[default_idx], 0, false, 4_000, |s, m| {
        if s == 4_000 {
            repro = Some(evaluate(m, &held, ds.train_rate_q16()));
        }
    });
    let r = repro.expect("4000 steps");
    let _ = writeln!(
        out,
        "\nReproduction of the first measurement (history 0, genesis default, 4,000 steps): skill {:+.3}.\n",
        skill(r.m, r.c)
    );
    let _ = writeln!(out, "{verdict_line}\n\n(time for this table: {:.0} s)\n", started.elapsed().as_secs_f64());
    out
}

fn main() {
    // One unpinned file (a task that is not in the genesis yet, e.g. PHY-12 v3, an internal working paper):
    // `REAL_PROTOCOL_FILE=<file.rds> REAL_PROTOCOL_NAME=<label> real_protocol - [out-file]`. Nothing else changes: same steps, same metrics.
    if let Ok(file) = std::env::var("REAL_PROTOCOL_FILE") {
        let bytes = std::fs::read(&file).expect("read the file");
        let ds = Dataset::parse(&bytes).expect("parse the file");
        let name = std::env::var("REAL_PROTOCOL_NAME").unwrap_or_else(|_| file.clone());
        let text = format!("Training seeds per step (K): {}\n\n{}", k(), run_table(&ds, ds.table_id(), &name));
        if let Some(path) = std::env::args().nth(2) {
            std::fs::write(path, &text).expect("write the output file");
        }
        println!("{text}");
        return;
    }
    let dir = std::env::args().nth(1).expect("usage: real_protocol <data-dir> [out-file]");
    install_dir(std::path::Path::new(&dir)).expect("the pinned files");
    let results: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = TABLES
            .iter()
            .map(|&(id, name)| {
                s.spawn(move || {
                    let ds = installed(id).expect("installed");
                    run_table(&ds, id, name)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    let text = format!("Training seeds per step (K): {}\n\n{}", k(), results.join("\n"));
    if let Some(path) = std::env::args().nth(2) {
        std::fs::write(path, &text).expect("write the output file");
    }
    println!("{text}");
}
