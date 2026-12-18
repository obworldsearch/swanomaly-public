// GEO-08 ETAS sensitivity (not part of the protocol; reported separately, the protocol verdict does not change): the corrected run simulated unbounded
// Gutenberg-Richter magnitudes and produced 4,251 events per catalog against 2,420 real. This repeats the simulation with the magnitudes truncated at the
// largest observed magnitude (5.8), using the fitted values printed by the run (rounded to the digits printed).
const W = 200;
const M0 = 2.7;
const B = 1.167;
const K = 3.0986;
const ALPHA = 1.3;
const C = 0.01165;
const P = 0.954;
const mu = [0.86, 0.436, 0.257, 0.102, 0.063];
const day0 = Date.UTC(2016, 0, 1);
const years = [2016, 2017, 2018, 2019, 2020].map((y) => ({ s: (Date.UTC(y, 0, 1) - day0) / 86400000, len: (Date.UTC(y + 1, 0, 1) - Date.UTC(y, 0, 1)) / 86400000 }));
const T = (Date.UTC(2021, 0, 1) - day0) / 86400000;
const omori = (u) => (Math.abs(P - 1) < 1e-9 ? C * Math.log(1 + u / C) : (C / (1 - P)) * (Math.pow(1 + u / C, 1 - P) - 1));
let seed = 20261206;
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
const dispersion = (times, step) => {
  const n = Math.floor(T / step);
  const a = new Array(n).fill(0);
  for (const t of times) {
    const k = Math.floor(t / step);
    if (k < n) a[k]++;
  }
  const mean = a.reduce((s, v) => s + v, 0) / n;
  return a.reduce((s, x) => s + (x - mean) * (x - mean), 0) / (n - 1) / mean;
};
function sim(cap) {
  const gr = () => {
    for (;;) {
      const m = M0 - Math.log10(rnd()) / B;
      if (m <= cap) return m;
    }
  };
  const out = [];
  const q = [];
  years.forEach((yr, k) => {
    for (let i = 0, n = poisson(mu[k] * yr.len); i < n; i++) q.push({ t: yr.s + rnd() * yr.len, m: gr() });
  });
  while (q.length && out.length < 400000) {
    const e = q.pop();
    out.push(e.t);
    const kids = poisson(K * Math.exp(ALPHA * (e.m - M0)) * omori(W));
    for (let i = 0; i < kids; i++) {
      const u = rnd();
      const tau = C * (Math.pow(1 + u * (Math.pow(1 + W / C, 1 - P) - 1), 1 / (1 - P)) - 1);
      if (e.t + tau < T) q.push({ t: e.t + tau, m: gr() });
    }
  }
  return out;
}
const quant = (a, x) => [...a].sort((u, v) => u - v)[Math.floor(x * a.length)];
for (const cap of [Infinity, 5.8]) {
  const dd = [];
  const dm = [];
  const cnt = [];
  for (let r = 0; r < 500; r++) {
    const t = sim(cap);
    cnt.push(t.length);
    dd.push(dispersion(t, 1));
    dm.push(dispersion(t, 30.4375));
  }
  console.log(`magnitudes cap ${cap}: events per catalog 2.5/50/97.5 %: ${quant(cnt, 0.025)} / ${quant(cnt, 0.5)} / ${quant(cnt, 0.975)} (real 2420); daily dispersion ${quant(dd, 0.025).toFixed(2)} / ${quant(dd, 0.5).toFixed(2)} / ${quant(dd, 0.975).toFixed(2)} (real 3.49); monthly ${quant(dm, 0.025).toFixed(1)} / ${quant(dm, 0.5).toFixed(1)} / ${quant(dm, 0.975).toFixed(1)} (real 44.5)`);
}
