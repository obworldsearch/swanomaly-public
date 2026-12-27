//! Research reader of the prediction files written by `real_protocol` (`REAL_PROTOCOL_PREDS`): per-history AUC and skill, the calibration
//! measures of an internal working paper section 3.4, and the paired comparison of two files built on the same
//! held-out records (an internal working paper pass line 1, `tess-v2-...` pass line 3).
//!
//! `real_paired <preds-A> [<preds-B>]` prints markdown. With two files the held-out records must be the same events in the same order (the
//! labels are compared) and the paired difference is B minus A. Floating point only here, for printing; no consensus path, no file written.
//!
//! Added for an internal working paper section 5, before any run of that protocol: for each file, the
//! block-bootstrap interval of the mean skill against the **held-out** base rate (one more printed line; no other output changes).
//!
//! Choices fixed in this file before any result was read:
//! - skill of a history = 1 - (sum of squared errors of the model) / (sum of squared errors of the file's training base rate), as the harness;
//! - the bootstrap is the harness's: 100 blocks of consecutive held-out records, 1,000 resamples, splitmix64 seed 1, the same blocks for every
//!   history, the paired statistic being the mean over histories of (skill B - skill A) on the resampled blocks, 2.5 % and 97.5 % points;
//! - calibration, per history then the mean over histories: mean prediction against positive share; slope and intercept of a logistic fit of
//!   the outcome on the logit of the prediction (25 Newton steps, predictions clamped to [0.001, 0.999] for the logit only); expected
//!   calibration error and the Brier reliability / resolution / uncertainty over ten equal-count bins of the prediction (sorted by prediction,
//!   ties by record index); skill against the held-out base rate.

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
    reason = "a private measurement reader"
)]

const BLOCKS: usize = 100;
const ONE: f64 = 65_536.0;

struct Preds {
    rate: i64,
    labels: Vec<bool>,
    /// per history, the Q16 predictions
    p: Vec<Vec<i32>>,
}

fn read(path: &str) -> Preds {
    let b = std::fs::read(path).expect("read the predictions file");
    assert_eq!(&b[..4], b"PRD1", "not a predictions file");
    let hist = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let rate = i64::from_le_bytes(b[12..20].try_into().unwrap());
    let labels: Vec<bool> = b[20..20 + n].iter().map(|&x| x == 1).collect();
    let mut off = 20 + n;
    let mut p = Vec::new();
    for _ in 0..hist {
        p.push((0..n).map(|i| i32::from_le_bytes(b[off + 4 * i..off + 4 * i + 4].try_into().unwrap())).collect());
        off += 4 * n;
    }
    assert_eq!(off, b.len(), "trailing bytes");
    Preds { rate, labels, p }
}

fn sq(p: i64, y: bool) -> u128 {
    let e = u128::from((p - if y { 65_536 } else { 0 }).unsigned_abs());
    e * e
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Per block, the squared errors of the model and of the training base rate, for one history.
fn blocks(pr: &Preds, h: usize) -> Vec<(u128, u128)> {
    let n = pr.labels.len();
    let mut out = vec![(0u128, 0u128); BLOCKS];
    for i in 0..n {
        let b = i * BLOCKS / n;
        out[b].0 += sq(i64::from(pr.p[h][i]), pr.labels[i]);
        out[b].1 += sq(pr.rate, pr.labels[i]);
    }
    out
}

fn skill_of(blocks: &[(u128, u128)], idx: &[usize]) -> f64 {
    let (m, c) = idx.iter().fold((0u128, 0u128), |a, &b| (a.0 + blocks[b].0, a.1 + blocks[b].1));
    1.0 - m as f64 / c as f64
}

/// Per block, the squared errors of the model and of the constant "the share of positives of the whole held-out part" (as the harness's
/// secondary column), for one history.
fn blocks_held(pr: &Preds, h: usize) -> Vec<(u128, u128)> {
    let n = pr.labels.len();
    let pos = pr.labels.iter().filter(|&&v| v).count() as u64;
    let held_rate = i64::try_from(pos * 65_536 / n as u64).unwrap_or(0);
    let mut out = vec![(0u128, 0u128); BLOCKS];
    for i in 0..n {
        let b = i * BLOCKS / n;
        out[b].0 += sq(i64::from(pr.p[h][i]), pr.labels[i]);
        out[b].1 += sq(held_rate, pr.labels[i]);
    }
    out
}

/// Mean over the histories of the skill against the held-out base rate, and its 2.5 % and 97.5 % points under the harness's block bootstrap
/// (100 blocks of consecutive held-out records, 1,000 resamples, splitmix64 seed 1, the same blocks for every history).
fn held_rate_interval(pr: &Preds) -> (f64, f64, f64) {
    let hist = pr.p.len();
    let bl: Vec<Vec<(u128, u128)>> = (0..hist).map(|h| blocks_held(pr, h)).collect();
    let all: Vec<usize> = (0..BLOCKS).collect();
    let mean = (0..hist).map(|h| skill_of(&bl[h], &all)).sum::<f64>() / hist as f64;
    let mut state = 1u64;
    let mut means = Vec::with_capacity(1_000);
    for _ in 0..1_000 {
        let idx: Vec<usize> = (0..BLOCKS).map(|_| (splitmix(&mut state) % BLOCKS as u64) as usize).collect();
        means.push((0..hist).map(|h| skill_of(&bl[h], &idx)).sum::<f64>() / hist as f64);
    }
    means.sort_by(|x, y| x.partial_cmp(y).unwrap());
    (mean, means[25], means[975])
}

fn auc(p: &[i32], y: &[bool]) -> f64 {
    let n = p.len();
    let mut v: Vec<(i32, bool)> = p.iter().copied().zip(y.iter().copied()).collect();
    v.sort_unstable_by_key(|x| x.0);
    let npos = v.iter().filter(|x| x.1).count() as f64;
    let nneg = n as f64 - npos;
    let (mut rank_sum, mut i) = (0.0, 0);
    while i < n {
        let mut j = i;
        while j < n && v[j].0 == v[i].0 {
            j += 1;
        }
        rank_sum += (i + 1 + j) as f64 / 2.0 * v[i..j].iter().filter(|x| x.1).count() as f64;
        i = j;
    }
    (rank_sum - npos * (npos + 1.0) / 2.0) / (npos * nneg)
}

fn logit(p: f64) -> f64 {
    let p = p.clamp(0.001, 0.999);
    (p / (1.0 - p)).ln()
}

/// Log-likelihood of the logistic fit with intercept `a` and slope `b` on the logits `x`.
fn loglik(x: &[f64], y: &[bool], a: f64, b: f64) -> f64 {
    x.iter()
        .zip(y)
        .map(|(xi, &yi)| {
            let z = a + b * xi;
            // log(1 + e^z) - y z, computed without overflow
            let softplus = if z > 0.0 { z + (-z).exp().ln_1p() } else { z.exp().ln_1p() };
            -(softplus - if yi { z } else { 0.0 })
        })
        .sum()
}

/// Intercept and slope of the logistic regression of y on logit(p): 25 Newton steps from (0, 1), each step halved (at most 40 times) until
/// the log-likelihood does not fall. (The halving was added after the first reading of the Kepler cross-mission files, where the plain
/// Newton step diverged on strongly shifted predictions; it changes no number of any run that had already converged.)
fn slope(p: &[i32], y: &[bool]) -> (f64, f64) {
    let x: Vec<f64> = p.iter().map(|&q| logit(f64::from(q) / ONE)).collect();
    let (mut a, mut b) = (0.0f64, 1.0f64);
    for _ in 0..25 {
        let (mut ga, mut gb, mut haa, mut hab, mut hbb) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (xi, &yi) in x.iter().zip(y) {
            let q = 1.0 / (1.0 + (-(a + b * xi)).exp());
            let r = f64::from(u8::from(yi)) - q;
            let w = q * (1.0 - q);
            ga += r;
            gb += r * xi;
            haa += w;
            hab += w * xi;
            hbb += w * xi * xi;
        }
        let det = haa * hbb - hab * hab;
        if det.abs() < 1e-12 {
            break;
        }
        let (da, db) = ((hbb * ga - hab * gb) / det, (haa * gb - hab * ga) / det);
        let base = loglik(&x, y, a, b);
        let mut t = 1.0;
        for _ in 0..40 {
            if loglik(&x, y, a + t * da, b + t * db) >= base {
                break;
            }
            t *= 0.5;
        }
        a += t * da;
        b += t * db;
    }
    (a, b)
}

struct Calib {
    large: f64,
    intercept: f64,
    slope: f64,
    ece: f64,
    reliability: f64,
    resolution: f64,
    uncertainty: f64,
    brier: f64,
    skill_held: f64,
    skill_train: f64,
    auc: f64,
}

fn calibration(pr: &Preds, h: usize) -> Calib {
    let n = pr.labels.len();
    let p = &pr.p[h];
    let y = &pr.labels;
    let pos = y.iter().filter(|&&v| v).count() as f64;
    let obar = pos / n as f64;
    let mean_p = p.iter().map(|&q| f64::from(q)).sum::<f64>() / ONE / n as f64;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (p[i], i));
    let (mut ece, mut rel, mut res) = (0.0, 0.0, 0.0);
    for k in 0..10 {
        let (lo, hi) = (k * n / 10, (k + 1) * n / 10);
        let m = (hi - lo) as f64;
        let pk = order[lo..hi].iter().map(|&i| f64::from(p[i])).sum::<f64>() / ONE / m;
        let ok = order[lo..hi].iter().filter(|&&i| y[i]).count() as f64 / m;
        ece += m / n as f64 * (pk - ok).abs();
        rel += m / n as f64 * (pk - ok) * (pk - ok);
        res += m / n as f64 * (ok - obar) * (ok - obar);
    }
    let (m, c) =
        p.iter().zip(y).fold((0u128, 0u128), |a, (&q, &yy)| (a.0 + sq(i64::from(q), yy), a.1 + sq(pr.rate, yy)));
    let held_rate = i64::try_from(pos as u64 * 65_536 / n as u64).unwrap_or(0);
    let ch = y.iter().fold(0u128, |a, &yy| a + sq(held_rate, yy));
    let (icpt, sl) = slope(p, y);
    Calib {
        large: mean_p - obar,
        intercept: icpt,
        slope: sl,
        ece,
        reliability: rel,
        resolution: res,
        uncertainty: obar * (1.0 - obar),
        brier: m as f64 / ONE / ONE / n as f64,
        skill_held: 1.0 - m as f64 / ch as f64,
        skill_train: 1.0 - m as f64 / c as f64,
        auc: auc(p, y),
    }
}

fn report(name: &str, pr: &Preds) {
    let n = pr.labels.len();
    let hist = pr.p.len();
    println!(
        "### {name}\n\n{hist} histories, {n} held-out records, positive share {:.3}, training base rate {:.3}.\n",
        pr.labels.iter().filter(|&&v| v).count() as f64 / n as f64,
        pr.rate as f64 / ONE
    );
    println!(
        "| history | skill (training rate) | skill (held-out rate) | AUC | calibration in the large (mean prediction - positive share) | slope | intercept | ECE (10 bins) | Brier | reliability | resolution | uncertainty |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let cs: Vec<Calib> = (0..hist).map(|h| calibration(pr, h)).collect();
    for (h, c) in cs.iter().enumerate() {
        println!(
            "| {} | {:+.3} | {:+.3} | {:.3} | {:+.4} | {:.3} | {:+.3} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} |",
            h + 1,
            c.skill_train,
            c.skill_held,
            c.auc,
            c.large,
            c.slope,
            c.intercept,
            c.ece,
            c.brier,
            c.reliability,
            c.resolution,
            c.uncertainty
        );
    }
    let mean = |f: &dyn Fn(&Calib) -> f64| cs.iter().map(f).sum::<f64>() / hist as f64;
    println!(
        "| **mean** | {:+.3} | {:+.3} | {:.3} | {:+.4} | {:.3} | {:+.3} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} |\n",
        mean(&|c| c.skill_train),
        mean(&|c| c.skill_held),
        mean(&|c| c.auc),
        mean(&|c| c.large),
        mean(&|c| c.slope),
        mean(&|c| c.intercept),
        mean(&|c| c.ece),
        mean(&|c| c.brier),
        mean(&|c| c.reliability),
        mean(&|c| c.resolution),
        mean(&|c| c.uncertainty)
    );
    let (m, lo, hi) = held_rate_interval(pr);
    println!(
        "Skill against the held-out base rate: mean over histories **{m:+.3}**; block-bootstrap 95 % interval of the mean (100 blocks, 1,000 resamples, seed 1): **{lo:+.3} .. {hi:+.3}**.\n"
    );
}

fn paired(a: &Preds, b: &Preds) {
    assert_eq!(a.labels, b.labels, "the two files do not hold the same held-out records");
    assert_eq!(a.p.len(), b.p.len(), "different numbers of histories");
    let hist = a.p.len();
    let ba: Vec<Vec<(u128, u128)>> = (0..hist).map(|h| blocks(a, h)).collect();
    let bb: Vec<Vec<(u128, u128)>> = (0..hist).map(|h| blocks(b, h)).collect();
    let all: Vec<usize> = (0..BLOCKS).collect();
    let diffs: Vec<f64> = (0..hist).map(|h| skill_of(&bb[h], &all) - skill_of(&ba[h], &all)).collect();
    let mean = diffs.iter().sum::<f64>() / hist as f64;
    let mut state = 1u64;
    let mut means = Vec::with_capacity(1_000);
    for _ in 0..1_000 {
        let idx: Vec<usize> = (0..BLOCKS).map(|_| (splitmix(&mut state) % BLOCKS as u64) as usize).collect();
        means.push((0..hist).map(|h| skill_of(&bb[h], &idx) - skill_of(&ba[h], &idx)).sum::<f64>() / hist as f64);
    }
    means.sort_by(|x, y| x.partial_cmp(y).unwrap());
    println!(
        "### Paired comparison (B minus A, same held-out records, same histories)\n\nSkill difference per history: {}. **Mean {:+.3}**; block-bootstrap 95 % interval of the mean difference (100 blocks, 1,000 resamples, seed 1): **{:+.3} .. {:+.3}**.\n",
        diffs.iter().map(|d| format!("{d:+.3}")).collect::<Vec<_>>().join(", "),
        mean,
        means[25],
        means[975]
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert!(!args.is_empty() && args.len() <= 2, "usage: real_paired <preds-A> [<preds-B>]");
    let a = read(&args[0]);
    report(&format!("A: {}", args[0]), &a);
    if let Some(second) = args.get(1) {
        let b = read(second);
        report(&format!("B: {second}"), &b);
        paired(&a, &b);
    }
}
