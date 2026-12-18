// GEO-08 protocol G (an internal working paper): ETAS fitted on the real Oklahoma catalog, analysis only.
//
//   node tools/geo08-etas-oklahoma.cjs <real data root>
//
// Time-only ETAS (Ogata form as printed by Shcherbakov, arXiv:2410.05049, Eq. 1): lambda(t) = mu_year + sum_i K exp[alpha (m_i - m0)] / ((t - t_i)/c + 1)^p.
// Train 2010-2015, test 2016-2020 (never used to fit K, alpha, c, p). Yearly backgrounds free (stand-in for the unknown injection history).
const fs = require("fs");
const root = process.argv[2];
if (!root) throw new Error("usage: node geo08-etas-oklahoma.cjs <real data root>");
const M0 = 2.7;
const B_HAT = 1.167; // Aki-Utsu b of protocol P3
const BETA = B_HAT * Math.LN10;
const W = 200; // days, kernel truncation
const day0 = Date.UTC(2010, 0, 1);
const dayOf = (iso) => (Date.parse(iso) - day0) / 86400000;
const rows = fs.readFileSync(root + "/real-geo08-usgs/oklahoma_2010_2020_M25.csv", "utf8").trim().split("\n").slice(1);
const ev = [];
for (const l of rows) {
  const m = l.match(/^([^,]+),[^,]*,[^,]*,[^,]*,([0-9.]+),/);
  if (m && Number(m[2]) >= M0 - 1e-9) ev.push({ t: dayOf(m[1]), m: Number(m[2]), y: Number(m[1].slice(0, 4)) });
}
ev.sort((a, b) => a.t - b.t);
const split = (Date.UTC(2016, 0, 1) - day0) / 86400000;
const end = (Date.UTC(2021, 0, 1) - day0) / 86400000;
const train = ev.filter((e) => e.t < split);
const test = ev.filter((e) => e.t >= split).map((e) => ({ ...e, t: e.t - split }));
const Ttest = end - split;
const yearsOf = (a, b) => {
  const out = [];
  for (let y = a; y <= b; y++) {
    const s = (Date.UTC(y, 0, 1) - day0) / 86400000;
    const e = (Date.UTC(y + 1, 0, 1) - day0) / 86400000;
    out.push({ y, s, len: e - s });
  }
  return out;
};
const trainYears = yearsOf(2010, 2015);
const testYears = yearsOf(2016, 2020).map((r) => ({ ...r, s: r.s - split }));
console.log(`events M>=${M0}: ${ev.length}; train ${train.length} (2010-2015), test ${test.length} (2016-2020)`);

function prepare(events, years, T) {
  const idx = events.map((e) => years.findIndex((yr) => e.t >= yr.s && e.t < yr.s + yr.len));
  const nb = events.map((e, i) => {
    const list = [];
    for (let j = i - 1; j >= 0; j--) {
      const dt = e.t - events[j].t;
      if (dt > W) break;
      list.push([j, dt]);
    }
    return list;
  });
  return { events, years, T, idx, nb };
}
// Integral of (1 + tau/c)^-p from 0 to u (the kernel is truncated at W days).
function omori(u, c, p) {
  return Math.abs(p - 1) < 1e-9 ? c * Math.log(1 + u / c) : (c / (1 - p)) * (Math.pow(1 + u / c, 1 - p) - 1);
}
// Negative log-likelihood with the yearly backgrounds profiled by EM.
function nll(D, par, keepMu) {
  const [lK, alpha, lc, p] = par;
  const K = Math.exp(lK);
  const c = Math.exp(lc);
  if (alpha <= 0 || alpha >= BETA - 1e-3 || c > 5 || c < 1e-5 || K > 1e3 || p < 0.3 || p > 3) return 1e12;
  const n = D.events.length;
  const trig = new Array(n).fill(0);
  const prod = D.events.map((e) => K * Math.exp(alpha * (e.m - M0)));
  for (let i = 0; i < n; i++) {
    let s = 0;
    for (const [j, dt] of D.nb[i]) s += prod[j] * Math.pow(1 + dt / c, -p);
    trig[i] = s;
  }
  let mu = D.years.map((yr, k) => Math.max(1e-6, D.idx.filter((v) => v === k).length / yr.len));
  for (let it = 0; it < 12; it++) {
    const acc = new Array(mu.length).fill(0);
    for (let i = 0; i < n; i++) {
      const lam = mu[D.idx[i]] + trig[i];
      acc[D.idx[i]] += mu[D.idx[i]] / lam;
    }
    mu = mu.map((_, k) => Math.max(1e-6, acc[k] / D.years[k].len));
  }
  let ll = 0;
  for (let i = 0; i < n; i++) ll += Math.log(mu[D.idx[i]] + trig[i]);
  for (let k = 0; k < mu.length; k++) ll -= mu[k] * D.years[k].len;
  for (let j = 0; j < n; j++) {
    const upto = Math.min(D.T - D.events[j].t, W);
    ll -= prod[j] * omori(upto, c, p);
  }
  if (keepMu) keepMu.mu = mu;
  return -ll;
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
const Dtrain = prepare(train, trainYears, split);
const f = (par) => nll(Dtrain, par);
let best = null;
for (const start of [
  [Math.log(0.05), 1.2, Math.log(0.01), 1.2],
  [Math.log(0.2), 1.8, Math.log(0.05), 0.8],
]) {
  let r = nm(f, start, [0.5, 0.3, 0.5, 0.2], 400);
  for (let k = 0; k < 3; k++) r = nm(f, r.x, [0.15, 0.1, 0.15, 0.08], 250);
  console.log(`start ${start.map((v) => v.toFixed(2)).join(",")} -> -loglik ${r.f.toFixed(2)}`);
  if (!best || r.f < best.f) best = r;
}
const [lK, alpha, lc, p] = best.x;
const K = Math.exp(lK);
const c = Math.exp(lc);
const branching = K * omori(W, c, p) * (BETA / (BETA - alpha));
const holder = {};
nll(Dtrain, best.x, holder);
console.log(`\nFIT on 2010-2015: K ${K.toFixed(4)}, alpha ${alpha.toFixed(3)} (beta ${BETA.toFixed(3)}), c ${c.toFixed(5)} days, p ${p.toFixed(3)}; branching ratio n = ${branching.toFixed(3)}`);
console.log(`  yearly backgrounds (events/day above M${M0}): ${holder.mu.map((m, i) => trainYears[i].y + ":" + m.toFixed(3)).join(" ")}`);
// Test-period backgrounds with the kernel fixed.
const Dtest = prepare(test, testYears, Ttest);
const holderTest = {};
const llTest = nll(Dtest, best.x, holderTest);
console.log(`test-period backgrounds (kernel fixed): ${holderTest.mu.map((m, i) => testYears[i].y + ":" + m.toFixed(3)).join(" ")}; -loglik ${llTest.toFixed(2)}`);

// Dispersion indices of the real test period.
const dispersion = (times, T, step) => {
  const nbin = Math.floor(T / step);
  const a = new Array(nbin).fill(0);
  for (const t of times) {
    const k = Math.floor(t / step);
    if (k < nbin) a[k]++;
  }
  const mean = a.reduce((s, v) => s + v, 0) / nbin;
  const v = a.reduce((s, x) => s + (x - mean) * (x - mean), 0) / (nbin - 1);
  return v / mean;
};
const realDaily = dispersion(test.map((e) => e.t), Ttest, 1);
const realMonthly = dispersion(test.map((e) => e.t), Ttest, 30.4375);
console.log(`\nreal test period 2016-2020: daily dispersion ${realDaily.toFixed(2)}, monthly (30.44 d) ${realMonthly.toFixed(2)}, events ${test.length}`);

let seed = 20261205;
const rnd = () => {
  seed ^= seed << 13;
  seed >>>= 0;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  seed >>>= 0;
  return (seed + 0.5) / 4294967296;
};
const poisson = (mu) => {
  if (mu < 30) {
    const L = Math.exp(-mu);
    let k = 0;
    let pr = 1;
    do {
      k++;
      pr *= rnd();
    } while (pr > L);
    return k - 1;
  }
  const u1 = rnd();
  const u2 = rnd();
  return Math.max(0, Math.round(mu + Math.sqrt(mu) * Math.sqrt(-2 * Math.log(u1)) * Math.cos(2 * Math.PI * u2)));
};
const gr = () => M0 - Math.log10(rnd()) / B_HAT;
function simulate(withTrigger) {
  const out = [];
  const queue = [];
  for (let k = 0; k < testYears.length; k++) {
    const n = poisson(holderTest.mu[k] * testYears[k].len);
    for (let i = 0; i < n; i++) queue.push({ t: testYears[k].s + rnd() * testYears[k].len, m: gr() });
  }
  while (queue.length > 0 && out.length < 400000) {
    const e = queue.pop();
    out.push(e.t);
    if (!withTrigger) continue;
    const mean = K * Math.exp(alpha * (e.m - M0)) * omori(W, c, p);
    const kids = poisson(mean);
    for (let i = 0; i < kids; i++) {
      const u = rnd();
      const tau = Math.abs(p - 1) < 1e-9 ? c * (Math.pow(1 + W / c, u) - 1) : c * (Math.pow(1 + u * (Math.pow(1 + W / c, 1 - p) - 1), 1 / (1 - p)) - 1);
      const t = e.t + tau;
      if (t < Ttest) queue.push({ t, m: gr() });
    }
  }
  return out;
}
for (const [label, trig] of [["ETAS (kernel from 2010-2015)", true], ["Poisson with the same yearly backgrounds", false]]) {
  const R = 500;
  const dd = [];
  const dm = [];
  const cnt = [];
  for (let r = 0; r < R; r++) {
    const t = simulate(trig);
    cnt.push(t.length);
    dd.push(dispersion(t, Ttest, 1));
    dm.push(dispersion(t, Ttest, 30.4375));
  }
  const q = (a, x) => [...a].sort((u, v) => u - v)[Math.floor(x * a.length)];
  const inside = (v, a) => v >= q(a, 0.025) && v <= q(a, 0.975);
  console.log(`\n${label}: ${R} catalogs; events per catalog median ${q(cnt, 0.5)} (real ${test.length})`);
  console.log(`  daily dispersion 2.5/50/97.5 %: ${q(dd, 0.025).toFixed(2)} / ${q(dd, 0.5).toFixed(2)} / ${q(dd, 0.975).toFixed(2)}; real ${realDaily.toFixed(2)} -> ${inside(realDaily, dd) ? "inside" : "OUTSIDE"}`);
  console.log(`  monthly dispersion 2.5/50/97.5 %: ${q(dm, 0.025).toFixed(2)} / ${q(dm, 0.5).toFixed(2)} / ${q(dm, 0.975).toFixed(2)}; real ${realMonthly.toFixed(2)} -> ${inside(realMonthly, dm) ? "inside" : "OUTSIDE"}`);
}
