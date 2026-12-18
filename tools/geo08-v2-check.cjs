// GEO-08 v2 selection check (an internal working paper): consistency step, then the held-out 2016-2020 rule.
//
//   node tools/geo08-v2-check.cjs <real data root>
//
// Uses the train fit of tools/geo08-etas-oklahoma.cjs (K 3.0986, alpha 1.300, c 0.01165 d, p 0.954; printed values), nothing fitted on the test years except the yearly backgrounds.
const fs = require("fs");
const root = process.argv[2];
if (!root) throw new Error("usage: node geo08-v2-check.cjs <real data root>");
const M0 = 2.7;
const LOWER = 2.65; // lower edge of the 2.7 bin
const B = 1.167;
const BETA = B * Math.LN10;
const W = 200;
const K = 3.0986;
const ALPHA = 1.3;
const C = 0.01165;
const P = 0.954;
const day0 = Date.UTC(2010, 0, 1);
const dayOf = (iso) => (Date.parse(iso) - day0) / 86400000;
const rows = fs.readFileSync(root + "/real-geo08-usgs/oklahoma_2010_2020_M25.csv", "utf8").trim().split("\n").slice(1);
const ev = [];
for (const l of rows) {
  const m = l.match(/^([^,]+),[^,]*,[^,]*,[^,]*,([0-9.]+),/);
  if (m && Number(m[2]) >= M0 - 1e-9) ev.push({ t: dayOf(m[1]), m: Number(m[2]) });
}
ev.sort((a, b) => a.t - b.t);
const split = (Date.UTC(2016, 0, 1) - day0) / 86400000;
const end = (Date.UTC(2021, 0, 1) - day0) / 86400000;
const train = ev.filter((e) => e.t < split);
const test = ev.filter((e) => e.t >= split).map((e) => ({ ...e, t: e.t - split }));
const Ttest = end - split;
const omori = (u) => (Math.abs(P - 1) < 1e-9 ? C * Math.log(1 + u / C) : (C / (1 - P)) * (Math.pow(1 + u / C, 1 - P) - 1));
const IW = omori(W);
// Consistency step.
const meanProdReal = train.reduce((s, e) => s + Math.exp(ALPHA * (e.m - M0)), 0) / train.length;
const nReal = K * IW * meanProdReal;
const eGR = Math.exp(-ALPHA * (LOWER - M0) * -1) * (BETA / (BETA - ALPHA)); // E[e^{alpha (m - 2.7)}] for GR from 2.65: e^{alpha (2.65 - 2.7)} beta/(beta - alpha)
const eGRcorrect = Math.exp(ALPHA * (LOWER - M0)) * (BETA / (BETA - ALPHA));
const nGR = K * IW * eGRcorrect;
const Kp = (K * nReal) / nGR;
console.log(`train catalog: ${train.length} events; mean productivity of the real magnitudes ${meanProdReal.toFixed(3)}; GR (from 2.65) ${eGRcorrect.toFixed(3)} (unused variant ${eGR.toFixed(3)})`);
console.log(`n_real = ${nReal.toFixed(3)}, n_GR = ${nGR.toFixed(3)}, K' = ${Kp.toFixed(4)} (K ${K}), model branching ratio after the step = ${(Kp * IW * eGRcorrect).toFixed(3)}`);
// Test-period backgrounds by EM with K'.
const testYears = [2016, 2017, 2018, 2019, 2020].map((y) => ({ s: (Date.UTC(y, 0, 1) - day0) / 86400000 - split, len: (Date.UTC(y + 1, 0, 1) - Date.UTC(y, 0, 1)) / 86400000 }));
const idx = test.map((e) => testYears.findIndex((yr) => e.t >= yr.s && e.t < yr.s + yr.len));
const prod = test.map((e) => Kp * Math.exp(ALPHA * (e.m - M0)));
const trig = test.map((e, i) => {
  let s = 0;
  for (let j = i - 1; j >= 0; j--) {
    const dt = e.t - test[j].t;
    if (dt > W) break;
    s += prod[j] * Math.pow(1 + dt / C, -P);
  }
  return s;
});
let mu = testYears.map((yr, k) => idx.filter((v) => v === k).length / yr.len);
for (let it = 0; it < 200; it++) {
  const acc = new Array(5).fill(0);
  for (let i = 0; i < test.length; i++) acc[idx[i]] += mu[idx[i]] / (mu[idx[i]] + trig[i]);
  mu = mu.map((_, k) => Math.max(1e-6, acc[k] / testYears[k].len));
}
console.log(`test-period backgrounds with K' (events/day): ${mu.map((m, i) => 2016 + i + ":" + m.toFixed(3)).join(" ")}`);
const dispersion = (times, step) => {
  const n = Math.floor(Ttest / step);
  const a = new Array(n).fill(0);
  for (const t of times) {
    const k = Math.floor(t / step);
    if (k < n) a[k]++;
  }
  const mean = a.reduce((s, v) => s + v, 0) / n;
  return a.reduce((s, x) => s + (x - mean) * (x - mean), 0) / (n - 1) / mean;
};
const realDaily = dispersion(test.map((e) => e.t), 1);
const realMonthly = dispersion(test.map((e) => e.t), 30.4375);
let seed = 20261207;
const rnd = () => {
  seed ^= seed << 13;
  seed >>>= 0;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  seed >>>= 0;
  return (seed + 0.5) / 4294967296;
};
const poisson = (m) => {
  if (m < 30) {
    const L = Math.exp(-m);
    let k = 0;
    let p = 1;
    do {
      k++;
      p *= rnd();
    } while (p > L);
    return k - 1;
  }
  return Math.max(0, Math.round(m + Math.sqrt(m) * Math.sqrt(-2 * Math.log(rnd())) * Math.cos(2 * Math.PI * rnd())));
};
const gr = () => LOWER - Math.log10(rnd()) / B;
function sim() {
  const out = [];
  const q = [];
  testYears.forEach((yr, k) => {
    for (let i = 0, n = poisson(mu[k] * yr.len); i < n; i++) q.push({ t: yr.s + rnd() * yr.len, m: gr() });
  });
  while (q.length && out.length < 400000) {
    const e = q.pop();
    out.push(e.t);
    const kids = poisson(Kp * Math.exp(ALPHA * (e.m - M0)) * IW);
    for (let i = 0; i < kids; i++) {
      const u = rnd();
      const tau = C * (Math.pow(1 + u * (Math.pow(1 + W / C, 1 - P) - 1), 1 / (1 - P)) - 1);
      if (e.t + tau < Ttest) q.push({ t: e.t + tau, m: gr() });
    }
  }
  return out;
}
const quant = (a, x) => [...a].sort((u, v) => u - v)[Math.floor(x * a.length)];
const R = 500;
const cnt = [];
const dd = [];
const dm = [];
for (let r = 0; r < R; r++) {
  const t = sim();
  cnt.push(t.length);
  dd.push(dispersion(t, 1));
  dm.push(dispersion(t, 30.4375));
}
const inside = (v, a) => v >= quant(a, 0.025) && v <= quant(a, 0.975);
console.log(`\nsimulated ${R} catalogs for 2016-2020:`);
console.log(`  events 2.5/50/97.5 %: ${quant(cnt, 0.025)} / ${quant(cnt, 0.5)} / ${quant(cnt, 0.975)}; real ${test.length} -> ${inside(test.length, cnt) ? "inside" : "OUTSIDE"}`);
console.log(`  daily dispersion ${quant(dd, 0.025).toFixed(2)} / ${quant(dd, 0.5).toFixed(2)} / ${quant(dd, 0.975).toFixed(2)}; real ${realDaily.toFixed(2)} -> ${inside(realDaily, dd) ? "inside" : "OUTSIDE"}`);
console.log(`  monthly dispersion ${quant(dm, 0.025).toFixed(1)} / ${quant(dm, 0.5).toFixed(1)} / ${quant(dm, 0.975).toFixed(1)}; real ${realMonthly.toFixed(1)} -> ${inside(realMonthly, dm) ? "inside" : "OUTSIDE"}`);
const ok = inside(test.length, cnt) && inside(realDaily, dd) && inside(realMonthly, dm);
console.log(ok ? "\nRULE MET on the held-out period: GEO-08 v2 may be built." : "\nRULE NOT MET: GEO-08 stays v1 (protocol).");
