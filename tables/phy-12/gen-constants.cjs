// Generates tables/phy-12/v1/src/constants.rs: the frozen integer tables of PHY-12 (TDD sections 2 and 5).
//
//   node tables/phy-12/gen-constants.cjs <directory holding dimuon-Jpsi.csv> > tables/phy-12/v1/src/constants.rs
//
// The CSV is CMS open data record 301 (CC0) and stays OUTSIDE the repository. The fit is a maximum Poisson likelihood
// on the 300 bins of 10 MeV between 2.0 and 5.0 GeV with the Gaussian width FIXED at 50 MeV (founder decision of
// 2026-12-02: the upper published resolution, TDD row 11). Free parameters: a, b, N_1, N_2. The background is
// integrated exactly over each bin; the Gaussians use the exact normal CDF (erfc by a convergent series / continued
// fraction, error below 1e-14). The output is a frozen table: consensus never recomputes it.
const fs = require("fs");
const dir = process.argv[2];
if (!dir) throw new Error("usage: node gen-constants.cjs <dir with dimuon-Jpsi.csv>");
const csv = fs.readFileSync(dir + "/dimuon-Jpsi.csv", "utf8").trim().split("\n").slice(1).map((l) => l.split(","));
const masses = csv.map((r) => Number(r[r.length - 1]));
const NB = 300;
const W = 0.01;
const LO = 2.0;
const MJ = 3.0969; // GeV, PDG 2026 (TDD row 2)
const MP = 3.686097; // GeV, PDG 2026 (TDD row 3)
const SIGMA = 0.05; // GeV, fixed (TDD row 11)
const counts = new Array(NB).fill(0);
for (const m of masses) {
  const i = Math.floor((m - LO) / W);
  if (i >= 0 && i < NB) counts[i]++;
}
// erf with error far below 1e-12: series for |x| < 3, continued fraction for erfc above.
function erf(x) {
  const ax = Math.abs(x);
  let r;
  if (ax < 3) {
    let term = ax;
    let sum = ax;
    for (let k = 1; k < 200; k++) {
      term *= (-ax * ax) / k;
      sum += term / (2 * k + 1);
      if (Math.abs(term) < 1e-18) break;
    }
    r = (2 / Math.sqrt(Math.PI)) * sum;
  } else {
    let f = 0;
    for (let k = 60; k >= 1; k--) f = k / 2 / (ax + f);
    r = 1 - Math.exp(-ax * ax) / Math.sqrt(Math.PI) / (ax + f);
  }
  return x < 0 ? -r : r;
}
const phi = (x) => 0.5 * (1 + erf(x / Math.SQRT2));
function means(p) {
  const [a, b, n1, n2] = p;
  const out = [];
  for (let i = 0; i < NB; i++) {
    const m0 = LO + i * W;
    const m1 = m0 + W;
    // Exact integral of exp(a + b (m - 2)) over the bin, per bin (b is per GeV, the bin is 0.01 GeV wide: the
    // density is per bin at the bin centre, so the integral over the bin divided by the bin width).
    const bg = Math.abs(b) < 1e-12 ? Math.exp(a) : (Math.exp(a) * (Math.exp(b * (m1 - LO)) - Math.exp(b * (m0 - LO)))) / (b * W);
    let mu = bg;
    mu += n1 * (phi((m1 - MJ) / SIGMA) - phi((m0 - MJ) / SIGMA));
    const s2 = SIGMA * (MP / MJ);
    mu += n2 * (phi((m1 - MP) / s2) - phi((m0 - MP) / s2));
    out.push(mu);
  }
  return out;
}
function nll(p) {
  if (p[2] < 0 || p[3] < 0) return 1e12;
  const mu = means(p);
  let s = 0;
  for (let i = 0; i < NB; i++) s += mu[i] - counts[i] * Math.log(mu[i]);
  return s;
}
function nm(f, x0, step, iters = 6000) {
  const n = x0.length;
  let pts = [x0.slice()];
  for (let i = 0; i < n; i++) {
    const x = x0.slice();
    x[i] += step[i];
    pts.push(x);
  }
  let vals = pts.map(f);
  for (let k = 0; k < iters; k++) {
    const idx = vals.map((v, i) => i).sort((a, b) => vals[a] - vals[b]);
    pts = idx.map((i) => pts[i]);
    vals = idx.map((i) => vals[i]);
    const c = new Array(n).fill(0);
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) c[j] += pts[i][j] / n;
    const xr = c.map((v, j) => v + (v - pts[n][j]));
    const fr = f(xr);
    if (fr < vals[0]) {
      const xe = c.map((v, j) => v + 2 * (v - pts[n][j]));
      const fe = f(xe);
      if (fe < fr) {
        pts[n] = xe;
        vals[n] = fe;
      } else {
        pts[n] = xr;
        vals[n] = fr;
      }
    } else if (fr < vals[n - 1]) {
      pts[n] = xr;
      vals[n] = fr;
    } else {
      const xc = c.map((v, j) => v + 0.5 * (pts[n][j] - v));
      const fc = f(xc);
      if (fc < vals[n]) {
        pts[n] = xc;
        vals[n] = fc;
      } else {
        for (let i = 1; i <= n; i++) {
          pts[i] = pts[i].map((v, j) => pts[0][j] + 0.5 * (v - pts[0][j]));
          vals[i] = f(pts[i]);
        }
      }
    }
  }
  const best = vals.indexOf(Math.min(...vals));
  return { x: pts[best], f: vals[best] };
}
let r = nm(nll, [Math.log(10), -0.8, 130, 11], [0.3, 0.3, 40, 10]);
for (let k = 0; k < 8; k++) r = nm(nll, r.x, [0.02, 0.02, 5, 3]);
const [a, b, n1, n2] = r.x;
const mu = means(r.x);
let dev = 0;
for (let i = 0; i < NB; i++) dev += counts[i] > 0 ? 2 * (mu[i] - counts[i] + counts[i] * Math.log(counts[i] / mu[i])) : 2 * mu[i];
const r0 = nm((p) => nll([p[0], p[1], p[2], 0]), [a, b, n1], [0.1, 0.1, 10]);
process.stderr.write(`fit (sigma fixed 50 MeV): a ${a.toFixed(5)}, b ${b.toFixed(5)} per GeV, N1 ${n1.toFixed(3)}, N2 ${n2.toFixed(3)}\n`);
process.stderr.write(`deviance ${dev.toFixed(2)} on ${NB - 4} bins-minus-parameters; psi(2S) improvement of -2 ln L ${(2 * (r0.f - r.f)).toFixed(3)}\n`);
process.stderr.write(`expected total ${mu.reduce((s, v) => s + v, 0).toFixed(2)}, observed ${masses.length}, in range ${counts.reduce((s, v) => s + v, 0)}\n`);
process.stderr.write(`mean range ${Math.min(...mu).toFixed(4)} .. ${Math.max(...mu).toFixed(4)}\n`);
const TWO32 = 4294967296n;
const TWO64 = 18446744073709551616n;
// Exact rounding to Q32.32: the value is below 16, so 2^32 * x has at most 36 bits: representable in a double.
const rawQ32 = (x) => BigInt(Math.round(x * 4294967296));
// Q0.64 of x < 1: scaling a double by a power of two is exact, so the rounding error is that of the double (1e-16 relative).
const rawQ64 = (x) => BigInt(Math.round(x * 2 ** 64));
const mus = mu.map(rawQ32);
const prefix = [0n];
for (let i = 0; i < NB; i++) prefix.push(prefix[i] + mus[i]);
const e0 = mus.map((v) => rawQ64(Math.exp(-Number(v) / 4294967296)));
const rows = (arr, per, suffix) => {
  const out = [];
  for (let i = 0; i < arr.length; i += per) out.push("    " + arr.slice(i, i + per).map((v) => v.toString() + suffix).join(", ") + ",");
  return out.join("\n");
};
process.stdout.write(`//! Frozen integer tables of PHY-12 v1 (TDD sections 2 and 5).
//!
//! GENERATED by \`tables/phy-12/gen-constants.cjs\` from the fit to CMS open data record 301 with sigma fixed at 50 MeV
//! (a ${a.toFixed(5)}, b ${b.toFixed(5)} per GeV, N_1 ${n1.toFixed(3)}, N_2 ${n2.toFixed(3)}); never edit by hand.

#![allow(clippy::unreadable_literal)]

/// Expected count of each of the 300 bins, Q32.32 raw (background integrated over the bin plus the two Gaussian peaks).
pub const MU: [u64; 300] = [
${rows(mus, 3, "u64")}
];

/// Cumulative expected counts: entry i is the sum of the means of bins 0 … i − 1 (entry 0 is 0), Q32.32 raw.
pub const MU_PREFIX: [u64; 301] = [
${rows(prefix, 3, "u64")}
];

/// e^(−mean) of each bin as Q0.64: the probability of a zero count, the start of the Poisson inversion.
pub const P_ZERO: [u64; 300] = [
${rows(e0, 2, "u64")}
];
`);
