// FIN-01 revision protocol F (an internal working paper): DCA-HPM (signed) and TPA-HPM against the real market.
//
//   node tools/fin01-revision.cjs <real data root> <dir with dca.txt and tpa.txt>
const fs = require("fs");
const [root, dir] = process.argv.slice(2);
if (!root || !dir) throw new Error("usage: node fin01-revision.cjs <real data root> <variants dir>");
const TWO32 = 4294967296;
const rows = fs.readFileSync(root + "/real-fin01-french/unzipped/F-F_Research_Data_Factors_daily.csv", "utf8").split("\n");
const r = [];
for (const l of rows) {
  const p = l.split(",");
  if (p.length >= 5 && /^\d{8}$/.test(p[0].trim())) r.push(Number(p[1]) + Number(p[4]));
}
const blocks = Math.floor(r.length / 256);
const real = [];
for (let b = 0; b < blocks; b++) real.push(-Math.min(...r.slice(b * 256, (b + 1) * 256)));
const read = (f) => fs.readFileSync(dir + "/" + f, "utf8").trim().split("\n").map((v) => Number(v) / TWO32).sort((a, b) => a - b);
const quant = (s, q) => s[Math.min(s.length - 1, Math.floor(q * s.length))];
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
function sup(realv, model) {
  const s = [...realv].sort((a, b) => a - b);
  const n = s.length;
  let d = 0;
  let at = 0;
  for (let i = 0; i < n; i++) {
    const f = cdfOf(model, s[i]);
    const m = Math.max(Math.abs((i + 1) / n - f), Math.abs(i / n - f));
    if (m > d) {
      d = m;
      at = s[i];
    }
  }
  return { d, at };
}
const band = Math.sqrt(Math.log(2 / 0.05) / (2 * blocks));
const rs = [...real].sort((a, b) => a - b);
console.log(`real: ${blocks} blocks of 256 trading days; 25/50/75/90/99 %: ${[0.25, 0.5, 0.75, 0.9, 0.99].map((q) => quant(rs, q).toFixed(2)).join(" / ")}; max ${rs[rs.length - 1].toFixed(2)}; 95% band ${band.toFixed(3)}`);
for (const [name, file] of [["A  DCA-HPM (signed)", "dca.txt"], ["B  TPA-HPM", "tpa.txt"]]) {
  const m = read(file);
  const { d, at } = sup(real, m);
  const tail = (x) => 1 - cdfOf(m, x - 1e-9);
  console.log(`${name}: model 25/50/75/90/99 %: ${[0.25, 0.5, 0.75, 0.9, 0.99].map((q) => quant(m, q).toFixed(2)).join(" / ")}; max ${m[m.length - 1].toFixed(2)}; sup|F_real - F_model| = ${d.toFixed(3)} (at ${at.toFixed(2)} %) -> ${d <= band ? "ELIGIBLE" : "not eligible"}; P(S>=10%) = ${tail(10).toExponential(2)}, P(S>=17.44%) = ${tail(17.44).toExponential(2)}`);
}
