// The four real-data tests of an internal working paper (private study; protocol fixed and fingerprinted before this ran).
//
//   node tools/real-data-tests.cjs <scratchpad dir holding real-*> <dir holding model_fin01.txt, model_swx01.txt, model_atm03.txt>
//
// Prints every number the protocol asks for. Nothing is tuned: the criteria are those written in the protocol.
const fs = require("fs");
const [root, modelDir] = process.argv.slice(2);
if (!root || !modelDir) throw new Error("usage: node real-data-tests.cjs <real data root> <model samples dir>");
const TWO32 = 4294967296;
const readModel = (f) => fs.readFileSync(modelDir + "/" + f, "utf8").trim().split("\n").map((v) => Number(v) / TWO32).sort((a, b) => a - b);
const quant = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
const cdfOf = (sorted, x) => {
  let lo = 0;
  let hi = sorted.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (sorted[mid] <= x) lo = mid + 1;
    else hi = mid;
  }
  return lo / sorted.length;
};
const QS = [0.25, 0.5, 0.75, 0.9, 0.99];
const qline = (sorted) => QS.map((q) => `${(q * 100).toFixed(0)}%: ${quant(sorted, q).toFixed(2)}`).join("  ");
// Largest distance between the real empirical CDF and the model CDF.
function supDistance(real, model) {
  const s = [...real].sort((a, b) => a - b);
  const n = s.length;
  let d = 0;
  let at = 0;
  for (let i = 0; i < n; i++) {
    const f = cdfOf(model, s[i]);
    const d1 = Math.abs((i + 1) / n - f);
    const d0 = Math.abs(i / n - f);
    if (Math.max(d1, d0) > d) {
      d = Math.max(d1, d0);
      at = s[i];
    }
  }
  return { d, at };
}
const dkw = (n) => Math.sqrt(Math.log(2 / 0.05) / (2 * n));
// Kolmogorov distribution tail Q(lambda).
function kolmogorovQ(l) {
  if (l < 0.2) return 1;
  let s = 0;
  for (let j = 1; j < 100; j++) s += 2 * (j % 2 ? 1 : -1) * Math.exp(-2 * j * j * l * l);
  return Math.max(0, Math.min(1, s));
}
const ksP = (d, n) => kolmogorovQ((Math.sqrt(n) + 0.12 + 0.11 / Math.sqrt(n)) * d);

// ---------------- P1: FIN-01 ----------------
console.log("== P1. FIN-01 against the real market (Fama/French daily total market return)");
{
  const rows = fs.readFileSync(root + "/real-fin01-french/unzipped/F-F_Research_Data_Factors_daily.csv", "utf8").split("\n");
  const r = [];
  for (const l of rows) {
    const p = l.split(",");
    if (p.length >= 5 && /^\d{8}$/.test(p[0].trim())) r.push(Number(p[1]) + Number(p[4]));
  }
  const blocks = Math.floor(r.length / 256);
  const real = [];
  for (let b = 0; b < blocks; b++) real.push(-Math.min(...r.slice(b * 256, (b + 1) * 256)));
  const model = readModel("model_fin01.txt");
  const { d, at } = supDistance(real, model);
  const band = dkw(blocks);
  console.log(`days ${r.length}, blocks of 256: ${blocks}; model attempts ${model.length}`);
  console.log(`real  S (largest one-day fall, %): ${qline([...real].sort((a, b) => a - b))}; max ${Math.max(...real).toFixed(2)}`);
  console.log(`model S                          : ${qline(model)}; max ${model[model.length - 1].toFixed(2)}`);
  console.log(`sup|F_real - F_model| = ${d.toFixed(3)} (at S = ${at.toFixed(2)}%), 95% band ${band.toFixed(3)}, KS p ~ ${ksP(d, blocks).toExponential(2)} -> ${d <= band ? "CONSISTENT" : "NOT CONSISTENT"}`);
  const tail = (x) => 1 - cdfOf(model, x - 1e-9);
  console.log(`model P(S >= 17.44%) = ${tail(17.44).toExponential(2)}; P(S >= 10%) = ${tail(10).toExponential(2)}; share of real blocks >= 10%: ${(real.filter((x) => x >= 10).length / blocks).toFixed(3)}`);
}

// ---------------- P2: SWX-01 ----------------
console.log("\n== P2. SWX-01 against the real Dst");
{
  const rows = fs.readFileSync(root + "/real-swx01-dst/omni2_dst_hourly.csv", "utf8").trim().split("\n").map((l) => l.split(","));
  const N = 8192;
  const blocks = Math.floor(rows.length / N);
  const all = [];
  const maxima = [1968.9, 1979.9, 1989.9, 2000.3, 2014.3];
  const solar = [];
  for (let b = 0; b < blocks; b++) {
    let mn = 1e9;
    for (let i = b * N; i < (b + 1) * N; i++) mn = Math.min(mn, Number(rows[i][1]));
    const centre = rows[b * N + N / 2][0];
    const y = Number(centre.slice(0, 4)) + (Date.parse(centre) - Date.parse(centre.slice(0, 4) + "-01-01T00:00:00Z")) / (365.25 * 86400000);
    all.push(-mn);
    if (maxima.some((m) => Math.abs(y - m) <= 2.5)) solar.push({ s: -mn, y });
  }
  const model = readModel("model_swx01.txt");
  console.log(`hourly values ${rows.length}, blocks of ${N} h: ${blocks}; solar-maximum blocks: ${solar.length}; model attempts ${model.length} (sigma_V provisional 0.30)`);
  console.log(`real  all blocks S (-min Dst, nT): ${qline([...all].sort((a, b) => a - b))}; max ${Math.max(...all)}`);
  console.log(`real  solar-max blocks             : ${solar.map((s) => s.s + "@" + s.y.toFixed(1)).join(" ")}`);
  console.log(`model S                            : ${qline(model)}; max ${model[model.length - 1].toFixed(0)}`);
  const pits = solar.map((s) => ({ ...s, pit: cdfOf(model, s.s) }));
  console.log(`PIT of solar-max blocks: ${pits.map((p) => p.pit.toFixed(3)).join(" ")}`);
  const sd = supDistance(solar.map((s) => s.s), model);
  const out = pits.some((p) => p.pit < 0.025 || p.pit > 0.975);
  const ksp = ksP(sd.d, solar.length);
  console.log(`sup|F_real - F_model| (solar-max) = ${sd.d.toFixed(3)}, KS p ~ ${ksp.toFixed(3)}; any PIT outside [0.025, 0.975]: ${out} -> ${out || ksp < 0.05 ? "CONFLICT" : "CONSISTENT"}`);
  const sdAll = supDistance(all, model);
  console.log(`all blocks (reported only): sup distance ${sdAll.d.toFixed(3)} (band ${dkw(blocks).toFixed(3)}); share of real blocks above the model median ${(all.filter((x) => x > quant(model, 0.5)).length / blocks).toFixed(2)}`);
}

// ---------------- P3: GEO-08 ----------------
console.log("\n== P3. GEO-08 against the real Oklahoma sequence (model assumptions only)");
{
  const rows = fs.readFileSync(root + "/real-geo08-usgs/oklahoma_2010_2020_M25.csv", "utf8").trim().split("\n").slice(1);
  const ev = [];
  for (const l of rows) {
    const m = l.match(/^([^,]+),[^,]*,[^,]*,[^,]*,([0-9.]+),/);
    if (m) ev.push({ t: m[1], mag: Math.round(Number(m[2]) * 10) / 10 });
  }
  const hist = {};
  for (const e of ev) hist[e.mag.toFixed(1)] = (hist[e.mag.toFixed(1)] || 0) + 1;
  let modeM = 0;
  let modeC = -1;
  for (const [m, c] of Object.entries(hist)) if (c > modeC) [modeM, modeC] = [Number(m), c];
  const Mc = Math.round((modeM + 0.2) * 10) / 10;
  const mags = ev.filter((e) => e.mag >= Mc - 1e-9).map((e) => e.mag);
  const N = mags.length;
  const dM = 0.1;
  const bOf = (arr) => Math.LOG10E / (arr.reduce((s, v) => s + v, 0) / arr.length - (Mc - dM / 2));
  const b = bOf(mags);
  const beta = b * Math.LN10;
  const ksStat = (arr, bb) => {
    const s = [...arr].sort((x, y) => x - y);
    const be = bb * Math.LN10;
    let d = 0;
    for (let i = 0; i < s.length; i++) {
      const F = 1 - Math.exp(-be * (s[i] + dM / 2 - (Mc - dM / 2)));
      const Fm = 1 - Math.exp(-be * (s[i] - dM / 2 - (Mc - dM / 2)));
      d = Math.max(d, Math.abs((i + 1) / s.length - F), Math.abs(i / s.length - Fm));
    }
    return d;
  };
  const dObs = ksStat(mags, b);
  let seed = 20261204;
  const rnd = () => {
    seed ^= seed << 13;
    seed >>>= 0;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    seed >>>= 0;
    return (seed + 0.5) / 4294967296;
  };
  let ge = 0;
  const B = 1000;
  for (let k = 0; k < B; k++) {
    const sim = [];
    for (let i = 0; i < N; i++) {
      const x = Mc - dM / 2 - Math.log(rnd()) / beta;
      sim.push(Math.round(x * 10) / 10);
    }
    const bb = bOf(sim);
    if (ksStat(sim, bb) >= dObs) ge++;
  }
  const pGR = ge / B;
  const mmax = Math.max(...mags);
  const pMax = Math.pow(1 - Math.pow(10, -b * (mmax - (Mc - dM / 2))), N);
  // Dispersion of daily and monthly counts (events at or above Mc).
  const days = new Map();
  const months = new Map();
  for (const e of ev) {
    if (e.mag < Mc - 1e-9) continue;
    days.set(e.t.slice(0, 10), (days.get(e.t.slice(0, 10)) || 0) + 1);
    months.set(e.t.slice(0, 7), (months.get(e.t.slice(0, 7)) || 0) + 1);
  }
  const disp = (m, total) => {
    const arr = new Array(total).fill(0);
    let i = 0;
    for (const v of m.values()) arr[i++] = v;
    const mean = arr.reduce((s, v) => s + v, 0) / total;
    const varr = arr.reduce((s, v) => s + (v - mean) * (v - mean), 0) / (total - 1);
    return varr / mean;
  };
  const dDay = disp(days, 4018);
  const dMon = disp(months, 132);
  const ci = [b - (1.96 * b) / Math.sqrt(N), b + (1.96 * b) / Math.sqrt(N)];
  console.log(`events ${ev.length}; Mc = mode ${modeM.toFixed(1)} + 0.2 = ${Mc.toFixed(1)}; N above Mc = ${N}; Mmax = ${mmax}`);
  console.log(`(a) Aki-Utsu b = ${b.toFixed(3)}; KS stat ${dObs.toFixed(4)}, parametric bootstrap p = ${pGR.toFixed(3)} (${B} runs) -> GR form ${pGR > 0.05 ? "CONSISTENT" : "NOT CONSISTENT"}`);
  console.log(`(b) P(Mmax <= ${mmax} | N, b, Mc) = ${pMax.toFixed(4)} -> ${pMax >= 0.025 && pMax <= 0.975 ? "CONSISTENT" : "NOT CONSISTENT"}`);
  console.log(`(c) dispersion index: daily ${dDay.toFixed(2)}, monthly ${dMon.toFixed(2)} (Poisson = 1) -> ${Math.abs(dDay - 1) <= 0.2 && Math.abs(dMon - 1) <= 0.2 ? "CONSISTENT" : "NO-CLUSTERING ASSUMPTION CONTRADICTED"}`);
  console.log(`(d) b = ${b.toFixed(3)}, 95% interval [${ci[0].toFixed(3)}, ${ci[1].toFixed(3)}]; the model's Basel b = 1.58 is ${1.58 >= ci[0] && 1.58 <= ci[1] ? "inside" : "outside"}`);
}

// ---------------- P4: ATM-03 ----------------
console.log("\n== P4. ATM-03 against one real rain gauge (Central Park, July, 24-hour totals)");
{
  const real = [];
  for (const y of [2016, 2017, 2018, 2019, 2020]) {
    const L = fs.readFileSync(`${root}/real-atm03-ghcnh/GHCNh_USW00094728_${y}.psv`, "utf8").split("\n");
    const h = L[0].split("|");
    const id = h.indexOf("DATE");
    const ip = h.indexOf("precipitation_24_hour");
    let mx = 0;
    let n = 0;
    for (const l of L.slice(1)) {
      if (!l) continue;
      const p = l.split("|");
      if (!p[id].startsWith(`${y}-07`)) continue;
      const v = p[ip];
      if (v === "" || v === undefined) continue;
      n++;
      mx = Math.max(mx, Number(v));
    }
    real.push({ y, mx, n });
  }
  const model = readModel("model_atm03.txt");
  console.log(`model S (field maximum of 24 h accumulation): ${qline(model)}; mean ${(model.reduce((s, v) => s + v, 0) / model.length).toFixed(1)}; attempts ${model.length}`);
  for (const r of real) console.log(`  July ${r.y}: largest 24-hour total ${r.mx} (from ${r.n} reports), PIT under the model ${cdfOf(model, r.mx).toFixed(3)}`);
  const conflict = real.some((r) => cdfOf(model, r.mx) > 0.975);
  console.log(`conflict (a real point above the model's field-maximum upper tail, PIT > 0.975): ${conflict}`);
}
