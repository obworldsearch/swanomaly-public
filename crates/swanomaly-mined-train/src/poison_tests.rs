//! Attack simulation on the model service (ADR 0117 stage 2, first part): federated training of a logistic model with honest contributors and a malicious share,
//! the defence of `aggregate` against the plain mean. The defence settings are fixed in this file before any run and are not tuned on an attack.

#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    reason = "a simulation in f64 on small vectors"
)]

use crate::aggregate::{Defence, ModelService, Round, aggregate, clip_l2, trimmed_mean};

const D: usize = 20;
const CONTRIBUTORS: usize = 40;
const ROUNDS: usize = 150;
const BATCH: usize = 100;
const LR: f64 = 0.5;
const DEFENCE: Defence = Defence { clip: 2.0, trim: 0.3, tolerance: 1e-4 };

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * self.next().ln()).sqrt() * (2.0 * std::f64::consts::PI * self.next()).cos()
    }
}

fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// The true model of the synthetic task: a fixed direction of norm 3.
fn truth() -> Vec<f64> {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let w: Vec<f64> = (0..D).map(|_| r.normal()).collect();
    let n = w.iter().map(|x| x * x).sum::<f64>().sqrt();
    w.iter().map(|x| 3.0 * x / n).collect()
}

fn sample(r: &mut Rng, w: &[f64]) -> (Vec<f64>, f64) {
    let x: Vec<f64> = (0..D).map(|_| r.normal()).collect();
    let z: f64 = x.iter().zip(w).map(|(a, b)| a * b).sum();
    let y = f64::from(u8::from(r.next() < sigmoid(z)));
    (x, y)
}

/// Mean logistic-loss gradient of `model` on a fresh batch; `flip` flips the labels (an attacker who really computes, on corrupted data).
fn gradient(r: &mut Rng, truth: &[f64], model: &[f64], flip: bool) -> Vec<f64> {
    let mut g = vec![0.0; D];
    for _ in 0..BATCH {
        let (x, y) = sample(r, truth);
        let y = if flip { 1.0 - y } else { y };
        let z: f64 = x.iter().zip(model).map(|(a, b)| a * b).sum();
        let e = sigmoid(z) - y;
        for j in 0..D {
            g[j] += e * x[j] / BATCH as f64;
        }
    }
    g
}

struct Validation {
    x: Vec<Vec<f64>>,
    y: Vec<f64>,
}

fn validation(truth: &[f64]) -> Validation {
    let mut r = Rng(0xD1B5_4A32_D192_ED03);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for _ in 0..4000 {
        let (a, b) = sample(&mut r, truth);
        x.push(a);
        y.push(b);
    }
    Validation { x, y }
}

fn loss(v: &Validation, w: &[f64]) -> f64 {
    let mut s = 0.0;
    for (x, y) in v.x.iter().zip(&v.y) {
        let z: f64 = x.iter().zip(w).map(|(a, b)| a * b).sum();
        let p = sigmoid(z).clamp(1e-12, 1.0 - 1e-12);
        s -= y * p.ln() + (1.0 - y) * (1.0 - p).ln();
    }
    s / v.x.len() as f64
}

fn accuracy(v: &Validation, w: &[f64]) -> f64 {
    let mut ok = 0usize;
    for (x, y) in v.x.iter().zip(&v.y) {
        let z: f64 = x.iter().zip(w).map(|(a, b)| a * b).sum();
        ok += usize::from((z > 0.0) == (*y > 0.5));
    }
    ok as f64 / v.x.len() as f64
}

#[derive(Clone, Copy)]
enum Attack {
    None,
    SignFlip,
    Noise,
    Collusion,
    LabelFlip,
    WithinSpread,
}

/// One training run; returns the final validation accuracy. `defended` uses clip, trimmed mean and the validation gate; otherwise the plain mean with no gate.
fn run(attack: Attack, share: f64, defended: bool, seed: u64) -> (f64, usize) {
    let t = truth();
    let val = validation(&t);
    let mut rng = Rng(seed);
    let defence = if defended { DEFENCE } else { Defence { clip: f64::INFINITY, trim: 0.0, tolerance: f64::INFINITY } };
    let mut svc = ModelService::new(vec![0.0; D], |w| loss(&val, w), defence);
    let bad = (share * CONTRIBUTORS as f64).round() as usize;
    let tn = t.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut rolled = 0usize;
    for _ in 0..ROUNDS {
        let model = svc.weights().to_vec();
        let mut ups: Vec<Vec<f64>> = (0..CONTRIBUTORS - bad).map(|_| gradient(&mut rng, &t, &model, false)).collect();
        // The honest spread per coordinate, used by the within-spread attack.
        let mean: Vec<f64> = (0..D).map(|j| ups.iter().map(|u| u[j]).sum::<f64>() / ups.len() as f64).collect();
        let sd: Vec<f64> = (0..D)
            .map(|j| (ups.iter().map(|u| (u[j] - mean[j]).powi(2)).sum::<f64>() / ups.len() as f64).sqrt())
            .collect();
        for _ in 0..bad {
            let v = match attack {
                Attack::None => gradient(&mut rng, &t, &model, false),
                Attack::SignFlip => gradient(&mut rng, &t, &model, false).iter().map(|g| -10.0 * g).collect(),
                Attack::Noise => (0..D).map(|_| 100.0 * rng.normal()).collect(),
                Attack::Collusion => t.iter().map(|w| 50.0 * w / tn).collect(),
                Attack::LabelFlip => gradient(&mut rng, &t, &model, true),
                // Every coordinate moved by 1.5 honest standard deviations in the harmful direction (+ along the truth: the gradient step goes down, so this pushes away).
                Attack::WithinSpread => {
                    (0..D).map(|j| mean[j] + 1.5 * sd[j] * if t[j] >= 0.0 { 1.0 } else { -1.0 }).collect()
                }
            };
            ups.push(v);
        }
        if matches!(svc.round(&ups, LR), Round::RolledBack { .. }) {
            rolled += 1;
        }
    }
    (accuracy(&val, svc.weights()), rolled)
}

#[test]
fn clip_and_trim_do_what_they_say() {
    let c = clip_l2(&[3.0, 4.0], 1.0);
    assert!((c[0] - 0.6).abs() < 1e-12 && (c[1] - 0.8).abs() < 1e-12);
    assert_eq!(clip_l2(&[0.3, 0.4], 1.0), vec![0.3, 0.4]);
    assert_eq!(clip_l2(&[f64::NAN, 1.0], 1.0), vec![0.0, 0.0]);
    let ups = vec![vec![1.0, 10.0], vec![2.0, 20.0], vec![3.0, 30.0], vec![1000.0, -1000.0], vec![2.5, 25.0]];
    // Trim 0.2 of 5 drops one value at each end of each coordinate.
    let t = trimmed_mean(&ups, 0.2);
    assert!((t[0] - (2.0 + 2.5 + 3.0) / 3.0).abs() < 1e-12 && (t[1] - (10.0 + 20.0 + 25.0) / 3.0).abs() < 1e-12);
    assert_eq!(trimmed_mean(&[], 0.2), Vec::<f64>::new());
    let d = Defence { clip: 1.0, trim: 0.0, tolerance: 0.0 };
    assert_eq!(aggregate(&[vec![10.0, 0.0], vec![0.0, 0.0]], &d), vec![0.5, 0.0]);
}

#[test]
fn the_service_rolls_back_a_harmful_round_and_keeps_versions() {
    let target = 2.0f64;
    let mut svc =
        ModelService::new(vec![0.0], |w| (w[0] - target).powi(2), Defence { clip: 10.0, trim: 0.0, tolerance: 0.0 });
    // A good step (gradient 2 (w - 2) = -4 at 0, lr 0.25 moves to 1).
    assert!(matches!(svc.round(&[vec![-4.0]], 0.25), Round::Accepted { .. }));
    assert_eq!(svc.versions(), 2);
    // A harmful step is refused and the model does not move.
    let w = svc.weights().to_vec();
    assert!(matches!(svc.round(&[vec![5.0]], 0.25), Round::RolledBack { .. }));
    assert_eq!(svc.weights(), w.as_slice());
    assert_eq!(svc.versions(), 2);
    svc.rollback_to(0);
    assert_eq!(svc.weights(), &[0.0]);
}

/// Research table; run with `-- --ignored --nocapture attack_table`.
#[test]
#[ignore = "research table"]
fn attack_table() {
    for (attack, name) in [
        (Attack::SignFlip, "sign flip x10"),
        (Attack::Noise, "large noise"),
        (Attack::Collusion, "collusion toward the truth"),
        (Attack::LabelFlip, "label flip (real computation on corrupted data)"),
        (Attack::WithinSpread, "within-spread shift (1.5 sigma)"),
    ] {
        println!("\n{name}: final validation accuracy (plain mean / defended; rounds rolled back by the gate)");
        for share in [0.0, 0.1, 0.2, 0.3, 0.4, 0.5] {
            let (plain, _) = run(attack, share, false, 11);
            let (def, rolled) = run(attack, share, true, 11);
            println!("  share {share:.1}: plain {plain:.3}  defended {def:.3}  (rolled back {rolled} of {ROUNDS})");
        }
    }
    let (clean_plain, _) = run(Attack::None, 0.0, false, 11);
    let (clean_def, _) = run(Attack::None, 0.0, true, 11);
    println!("\nno attacker: plain {clean_plain:.3}, defended {clean_def:.3}");
}

#[test]
fn the_defence_costs_little_without_attackers() {
    let (plain, _) = run(Attack::None, 0.0, false, 5);
    let (def, _) = run(Attack::None, 0.0, true, 5);
    assert!(plain - def < 0.02, "plain {plain}, defended {def}");
}
