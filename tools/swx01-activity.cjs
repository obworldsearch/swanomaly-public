// SWX-01 activity protocol (an internal working paper): activity drawn per window from the two documented maximum rates.
//
//   node tools/swx01-activity.cjs <real data root> <activity grid dir>
const fs = require("fs");
const [root, gridDir] = process.argv.slice(2);
if (!root || !gridDir) throw new Error("usage: node swx01-activity.cjs <real data root> <grid dir>");
const TWO32 = 4294967296;
const rows = fs.readFileSync(root + "/real-swx01-dst/omni2_dst_hourly.csv", "utf8").trim().split("\n").map((l) => l.split(","));
const N = 8192;
const blocks = Math.floor(rows.length / N);
const maxima = [1968.9, 1979.9, 1989.9, 2000.3, 2014.3];
const solar = [];
for (let b = 0; b < blocks; b++) {
  let mn = 1e9;
  for (let i = b * N; i < (b + 1) * N; i++) mn = Math.min(mn, Number(rows[i][1]));
  const centre = rows[b * N + N / 2][0];
  const y = Number(centre.slice(0, 4)) + (Date.parse(centre) - Date.parse(centre.slice(0, 4) + "-01-01T00:00:00Z")) / (365.25 * 86400000);
  if (maxima.some((m) => Math.abs(y - m) <= 2.5)) solar.push({ s: -mn, y });
}
const train = solar.filter((b) => b.y < 1995).map((b) => b.s);
const test = solar.filter((b) => b.y >= 1995).map((b) => b.s);
console.log(`solar-maximum blocks ${solar.length}: train ${train.length}, test ${test.length}`);
const load = (name, sg, rate) => fs.readFileSync(`${gridDir}/${name}_${sg}_${rate}.txt`, "utf8").trim().split("\n").map((v) => Number(v) / TWO32);
const sortAsc = (a) => a.sort((x, y) => x - y);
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
function sup(real, model) {
  const s = [...real].sort((a, b) => a - b);
  const n = s.length;
  let d = 0;
  for (let i = 0; i < n; i++) {
    const f = cdfOf(model, s[i]);
    d = Math.max(d, Math.abs((i + 1) / n - f), Math.abs(i / n - f));
  }
  return d;
}
function kolmogorovQ(l) {
  if (l < 0.2) return 1;
  let s = 0;
  for (let j = 1; j < 100; j++) s += 2 * (j % 2 ? 1 : -1) * Math.exp(-2 * j * j * l * l);
  return Math.max(0, Math.min(1, s));
}
const ksP = (d, n) => kolmogorovQ((Math.sqrt(n) + 0.12 + 0.11 / Math.sqrt(n)) * d);
const quant = (s, q) => s[Math.min(s.length - 1, Math.floor(q * s.length))];
console.log("\nCandidate M (mixture of the two documented maximum rates 16.4 and 15.2 per year):");
const result = {};
for (const core of ["burton", "om"]) {
  let best = null;
  for (const sg of ["0.05", "0.10", "0.15", "0.20", "0.25", "0.30"]) {
    const model = sortAsc([...load(core, sg, 1640), ...load(core, sg, 1520)]);
    const dTr = sup(train, model);
    const dTe = sup(test, model);
    console.log(`  ${core.padEnd(6)} ${sg}: ${[0.25, 0.5, 0.75, 0.9, 0.99].map((x) => quant(model, x).toFixed(0)).join("/").padEnd(22)} train ${dTr.toFixed(3)} (p ${ksP(dTr, train.length).toFixed(3)})  test ${dTe.toFixed(3)} (p ${ksP(dTe, test.length).toFixed(3)})`);
    if (best === null || dTr < best.dTr) best = { sg, dTr, model };
  }
  result[core] = best;
}
console.log("\nFit on train, check on test (protocol rules):");
let winner = null;
for (const [core, best] of Object.entries(result)) {
  const pTr = ksP(best.dTr, train.length);
  const dTe = sup(test, best.model);
  const pTe = ksP(dTe, test.length);
  const pits = test.map((s) => cdfOf(best.model, s));
  const pitOk = pits.every((p) => p >= 0.025 && p <= 0.975);
  const eligible = pTr >= 0.05 && pitOk && pTe >= 0.05;
  console.log(`  ${core}: sigma_V* = ${best.sg}; train p ${pTr.toFixed(3)}; test KS ${dTe.toFixed(3)} p ${pTe.toFixed(3)}; test PITs ${pits.map((p) => p.toFixed(2)).join(" ")} (all inside: ${pitOk}) -> ${eligible ? "ELIGIBLE" : "not eligible"}`);
  if (eligible && (winner === null || dTe < winner.dTe)) winner = { core, sg: best.sg, dTe };
}
console.log(winner ? `\nWINNER: core ${winner.core}, sigma_V ${winner.sg}` : "\nNO CANDIDATE IS ELIGIBLE: SWX-01 stays as it is.");
console.log("\nDiagnostic (rate scale factors of 16.4/yr, never adoptable): median S and distances");
for (const [core, name, sg] of [["burton", "Burton", "0.05"], ["om", "O'Brien-McPherron", "0.30"]]) {
  for (const rate of [1640, 1230, 820, 574, 410]) {
    const model = sortAsc(load(core, sg, rate));
    console.log(`  ${name} sigma_V ${sg}, ${(rate / 100).toFixed(1)}/yr: model median ${quant(model, 0.5).toFixed(0)} nT; train distance ${sup(train, model).toFixed(3)}, test distance ${sup(test, model).toFixed(3)}`);
  }
}
