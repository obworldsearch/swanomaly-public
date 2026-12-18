// One-off numeric check (ADR 0118, "found on the way"): the per-table correction c_t of spec §6.8 step 4 adds
// log2(clamp(dt, 1, 720) / 120) / 32 per block of its table. If the calibration is exact the block time is
// exponential with mean 120 s, and the mean of that log is about -0.82 bit, so c_t is pushed to its -4 bit clamp.
// Floating point, not the node's fixed-point arithmetic. Run: node tools/ct-drift-check.mjs
let s = 7;
const r = () => {
  s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
  return s / 4294967296;
};
const dt = () => Math.min(720, Math.max(1, -Math.log(1 - r()) * 120));
let m = 0;
const n = 400000;
for (let i = 0; i < n; i++) m += Math.log2(dt() / 120);
console.log('mean of log2(dt/120) per block:', (m / n).toFixed(3));
for (const runs of [1, 2, 3]) {
  let c = 0;
  const trace = [];
  for (let i = 1; i <= 2000; i++) {
    c = Math.max(-4, Math.min(4, c + Math.log2(dt() / 120) / 32));
    if ([50, 100, 200, 500, 2000].includes(i)) trace.push(`${i}: ${c.toFixed(2)}`);
  }
  console.log(`run ${runs}, c_t in bits after n blocks of the table:`, trace.join('  '));
}
