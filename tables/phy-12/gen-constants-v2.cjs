// Generates tables/phy-12/v2/src/constants.rs: the frozen integer tables of PHY-12 v2.
//
//   node tables/phy-12/gen-constants-v2.cjs <directory holding Dimuon_DoubleMu.csv> > tables/phy-12/v2/src/constants.rs
//
// The CSV is CMS open data record 5201 (CC0, 100,000 events, adler32 5b87a72a) and stays OUTSIDE the repository.
// The rules applied here are those of an internal working paper, written before this fit:
// events with 2.0 <= M < 5.0 GeV in 300 bins of 10 MeV; maximum Poisson likelihood; background exp(polynomial of degree d in
// x = m - 2 GeV) integrated per bin (Simpson, 16 sub-intervals); degree rule: the smallest d whose next degree improves
// -2 ln L by less than 6.63; width rule: sigma fitted, fixed at 50 MeV and refitted if the fit exceeds 50 MeV. The comparison
// with the v1 form (degree 1, sigma 50 MeV) on the same data is printed to stderr whatever the outcome.
// The output is a frozen table: consensus never recomputes it.
const fs = require("fs");
const dir = process.argv[2];
if (!dir) throw new Error("usage: node gen-constants-v2.cjs <dir with Dimuon_DoubleMu.csv>");
const csv = fs.readFileSync(dir + "/Dimuon_DoubleMu.csv", "utf8").trim().split("\n").slice(1);
const masses = csv.map((l) => Number(l.split(",").pop()));
const NB = 300;
const W = 0.01;
const LO = 2.0;
const MJ = 3.0969; // GeV, PDG 2026
const MP = 3.686097; // GeV, PDG 2026
const counts = new Array(NB).fill(0);
for (const m of masses) {
  const i = Math.floor((m - LO) / W);
  if (i >= 0 && i < NB) counts[i]++;
}
const NEV = counts.reduce((s, v) => s + v, 0);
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
// Simpson integral of exp(poly(x)) over each bin / bin width; poly coefficients c[0..d] in x = m - 2.
function bgBin(c, i) {
  const m0 = i * W;
  const n = 16;
  const h = W / n;
  let s = 0;
  for (let j = 0; j <= n; j++) {
    const x = m0 + j * h;
    let p = 0;
    for (let k = c.length - 1; k >= 0; k--) p = p * x + c[k];
    const f = Math.exp(p);
    s += f * (j === 0 || j === n ? 1 : j % 2 === 1 ? 4 : 2);
  }
  return (s * h) / 3 / W;
}
function means(par, d, sigma) {
  const c = par.slice(0, d + 1);
  const n1 = par[d + 1];
  const n2 = par[d + 2];
  const sg = sigma ?? par[d + 3];
  const out = [];
  for (let i = 0; i < NB; i++) {
    const m0 = LO + i * W;
    const m1 = m0 + W;
    let mu = bgBin(c, i);
    mu += n1 * (phi((m1 - MJ) / sg) - phi((m0 - MJ) / sg));
    const s2 = sg * (MP / MJ);
    mu += n2 * (phi((m1 - MP) / s2) - phi((m0 - MP) / s2));
    out.push(mu);
  }
  return out;
}
function makeNll(d, sigma) {
  return (par) => {
    if (par[d + 1] < 0 || par[d + 2] < 0) return 1e12;
    if (sigma === undefined && (par[d + 3] < 0.005 || par[d + 3] > 0.2)) return 1e12;
    const mu = means(par, d, sigma);
    let s = 0;
    for (let i = 0; i < NB; i++) {
      if (!(mu[i] > 0)) return 1e12;
      s += mu[i] - counts[i] * Math.log(mu[i]);
    }
    return s;
  };
}
function nm(f, x0, step, iters) {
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
// Fit degree d; `sigma` undefined = free. Several restarts of Nelder-Mead from a log-linear start; the best is kept.
function fit(d, sigma, start) {
  const nll = makeNll(d, sigma);
  const bg0 = start ?? [Math.log(Math.max(1, NEV / NB)), -0.8, ...new Array(Math.max(0, d - 1)).fill(0)].slice(0, d + 1);
  const x0 = [...bg0, 0.1 * NEV * 0.0 + 1500, 100, ...(sigma === undefined ? [0.03] : [])];
  const step = [...bg0.map((_, i) => (i === 0 ? 0.3 : 0.2 / (i + 1))), 400, 60, ...(sigma === undefined ? [0.01] : [])];
  let r = nm(nll, x0, step, 8000);
  for (let k = 0; k < 14; k++) r = nm(nll, r.x, step.map((s) => s * 0.3 ** (k / 3)), 6000);
  return r;
}
function deviance(mu) {
  let dev = 0;
  for (let i = 0; i < NB; i++) dev += counts[i] > 0 ? 2 * (mu[i] - counts[i] + counts[i] * Math.log(counts[i] / mu[i])) : 2 * mu[i];
  return dev;
}
const fits = {};
let prev = null;
for (const d of [1, 2, 3]) {
  const r = fit(d, undefined, prev ? [...prev.x.slice(0, prev.d + 1), 0] : undefined);
  fits[d] = { ...r, d };
  prev = { x: r.x, d };
  process.stderr.write(`degree ${d}: -2lnL ${(2 * r.f).toFixed(2)} sigma ${(r.x[d + 3] * 1000).toFixed(2)} MeV N1 ${r.x[d + 1].toFixed(1)} N2 ${r.x[d + 2].toFixed(1)}\n`);
}
let chosen = 3;
for (const d of [1, 2]) {
  const gain = 2 * (fits[d].f - fits[d + 1].f);
  process.stderr.write(`improvement of degree ${d + 1} over ${d}: ${gain.toFixed(2)} (threshold 6.63)\n`);
  if (gain < 6.63) {
    chosen = d;
    break;
  }
}
let best = fits[chosen];
let sigmaFixed;
if (best.x[chosen + 3] > 0.05) {
  sigmaFixed = 0.05;
  const r = fit(chosen, sigmaFixed, best.x.slice(0, chosen + 1));
  best = { ...r, d: chosen };
  process.stderr.write(`sigma fit above 50 MeV: fixed at 50 MeV and refitted\n`);
}
const d = chosen;
const par = best.x;
const mu = means(par, d, sigmaFixed);
const sigma = sigmaFixed ?? par[d + 3];
const dofv2 = NB - (d + 1) - 2 - (sigmaFixed === undefined ? 1 : 0);
const devV2 = deviance(mu);
// v1 form on the same data: degree 1, sigma fixed at 50 MeV.
const v1 = fit(1, 0.05);
const devV1 = deviance(means(v1.x, 1, 0.05));
const dofv1 = NB - 2 - 2;
process.stderr.write(`CHOSEN degree ${d}, sigma ${(sigma * 1000).toFixed(2)} MeV${sigmaFixed ? " (fixed)" : " (fitted)"}, parameters ${par.map((v) => v.toFixed(5)).join(" ")}\n`);
process.stderr.write(`v2 deviance ${devV2.toFixed(2)} / ${dofv2} = ${(devV2 / dofv2).toFixed(4)}\n`);
process.stderr.write(`v1 form on the same data: deviance ${devV1.toFixed(2)} / ${dofv1} = ${(devV1 / dofv1).toFixed(4)}\n`);
process.stderr.write(`psi(2S) yield ${par[d + 2].toFixed(1)}; expected total ${mu.reduce((s, v) => s + v, 0).toFixed(2)}, observed ${NEV}; mean range ${Math.min(...mu).toFixed(3)} .. ${Math.max(...mu).toFixed(2)}\n`);
// Frozen tables.
const rawQ32 = (x) => BigInt(Math.round(x * 4294967296));
const rawQ64 = (x) => BigInt(Math.round(x * 2 ** 64));
const mus = mu.map(rawQ32);
const prefix = [0n];
for (let i = 0; i < NB; i++) prefix.push(prefix[i] + mus[i]);
// Mode k0 = floor(mu); pmf(k0) and the cumulative F(k0) from the quantised mean (the one the sampler uses).
const modes = [];
const pm = [];
const fm = [];
for (let i = 0; i < NB; i++) {
  const m = Number(mus[i]) / 4294967296;
  const k0 = Math.floor(m);
  let lnk = 0;
  for (let j = 2; j <= k0; j++) lnk += Math.log(j);
  const p0 = Math.exp(-m + k0 * Math.log(m) - lnk);
  let cum = p0;
  let p = p0;
  for (let k = k0; k > 0; k--) {
    p = (p * k) / m;
    cum += p;
    if (p < 1e-30) break;
  }
  modes.push(k0);
  pm.push(rawQ64(p0));
  fm.push(rawQ64(Math.min(cum, 1 - 2 ** -53)));
}
const rowsOf = (arr, per, suffix) => {
  const out = [];
  for (let i = 0; i < arr.length; i += per) out.push("    " + arr.slice(i, i + per).map((v) => v.toString() + suffix).join(", ") + ",");
  return out.join("\n");
};
process.stdout.write(`//! Frozen integer tables of PHY-12 v2 (TDD v2).
//!
//! GENERATED by \`tables/phy-12/gen-constants-v2.cjs\` from the fit to CMS open data record 5201 (14,846 events between 2.0 and
//! 5.0 GeV): background exp(polynomial of degree ${d}), sigma ${(sigma * 1000).toFixed(2)} MeV${sigmaFixed ? " (fixed)" : " (fitted)"}; never edit by hand.

#![allow(clippy::unreadable_literal)]

/// Expected count of each of the 300 bins, Q32.32 raw (background integrated over the bin plus the two Gaussian peaks).
pub const MU: [u64; 300] = [
${rowsOf(mus, 3, "u64")}
];

/// Cumulative expected counts: entry i is the sum of the means of bins 0 … i − 1 (entry 0 is 0), Q32.32 raw.
pub const MU_PREFIX: [u64; 301] = [
${rowsOf(prefix, 3, "u64")}
];

/// Mode of each bin's Poisson law, floor(mean): where the sampler starts.
pub const MODE: [u16; 300] = [
${rowsOf(modes, 12, "u16")}
];

/// Probability of the mode, Q0.64.
pub const P_MODE: [u64; 300] = [
${rowsOf(pm, 2, "u64")}
];

/// Cumulative probability up to and including the mode, Q0.64.
pub const F_MODE: [u64; 300] = [
${rowsOf(fm, 2, "u64")}
];
`);
