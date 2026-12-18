// Economic model of "miners choose the cheap tables" (an internal working paper).
// A MODEL of the rules (global ASERT as in difficulty.rs, table drawn per block by weight, one round pool split per
// share), NOT the node and NOT a measurement: its only inputs are the measured cycles per attempt of the five
// launch-set tables built so far. Private, nothing here is published.
//
// Run: node tools/table-hopping-sim.mjs [blocks] [seed]
//
// Model, in short:
//  - N miners of the same speed (cycles/s). A fraction f of them (hoppers) can use their machine elsewhere for an
//    income a per second; the others (honest) always mine.
//  - Block of table t needs 2^L attempts on average (the table's cost enters nothing in the rules). With the fix
//    ("work factor") it needs 2^L x c_ref / c_t_registered attempts instead.
//  - Mean block time = attempts / (attempts per second of the miners who mine this round); exponential.
//  - Round pool R = 1 split per share: a miner earns R x his attempts / all attempts of the round (expected value).
//  - A hopper mines a round only if his mining income per second (R x speed / (c_t x attempts)) is at least a.
//  - ASERT: L_h = L_0 + (T x h - (t_{h-1} - t_0)) / tau, T = 120 s, tau = 3,600 s (the spec's values), no timestamp lie.

const BLOCKS = Number(process.argv[2] ?? 200000);
const SEED = Number(process.argv[3] ?? 2026);
const BURN = 20000;
const N = 1000;
const SPEED = 2e9; // cycles per second per miner
const T = 120;
const TAU = 3600;
// Measured cycles per attempt (manifests of the built tables); weights are the default 100 for all.
const TABLES = [
  { id: 'SWX-01', c: 6.7e5 },
  { id: 'GEO-08', c: 1.62e6 },
  { id: 'ATM-04', c: 1.28e7 },
  { id: 'ATM-03', c: 2.7e7 },
  { id: 'OCE-01', c: 3.4e7 },
];
const CBAR = TABLES.reduce((s, t) => s + t.c, 0) / TABLES.length;

function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function quantile(sorted, q) {
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
}

function run({ name, f, rho, fix, staleSwx, adapt = false, uClamp = 4, norm = false }) {
  // Adaptive per-table term u_t in bits (ADR 0118 proposal): u_t -= (clamp(dt, 1, 720) - T) / T / 64 per block of t.
  const u = TABLES.map(() => 0);
  const rand = rng(SEED);
  const hop = Math.round(f * N);
  const honest = N - hop;
  // Baseline long-run income per miner per second without hoppers is R / (T x N) (one pool per block).
  const alt = (rho * 1) / (T * N);
  // True cost of a table can differ from the registered one (a stale factor): SWX-01 twice cheaper than registered.
  const trueCost = (t) => (staleSwx && t.id === 'SWX-01' ? t.c / 2 : t.c);
  let L = Math.log2((T * N * SPEED) / CBAR);
  const L0 = L;
  let time = 0;
  const perTable = TABLES.map(() => ({ blocks: 0, durations: [], hopperShare: 0, honestPay: 0, hopperPay: 0 }));
  let measuredTime = 0;
  let measuredBlocks = 0;
  let maxGap = 0;
  let hopperPay = 0;
  let honestPay = 0;
  let hopperIdleTime = 0;
  for (let h = 1; h <= BLOCKS + BURN; h++) {
    const ti = Math.floor(rand() * TABLES.length);
    const t = TABLES[ti];
    const attempts = (fix ? 2 ** L * (CBAR / t.c) : 2 ** L) * 2 ** u[ti]; // registered cost c_t is t.c
    const rate = (n) => (n * SPEED) / trueCost(t); // attempts per second of n miners
    // Hopper's income per second of mining this round at the current difficulty.
    const mineRate = (1 * SPEED) / trueCost(t) / attempts;
    const hoppersIn = mineRate >= alt ? hop : 0;
    const A = rate(honest + hoppersIn);
    const d = (-Math.log(1 - rand()) * attempts) / A;
    time += d;
    if (adapt) {
      const dc = Math.min(Math.max(d, 1), 720);
      u[ti] = Math.min(uClamp, Math.max(-uClamp, u[ti] - (dc - T) / T / 64));
      if (norm) {
        const m = u.reduce((x, y) => x + y, 0) / u.length;
        for (let k = 0; k < u.length; k++) u[k] -= m; // the mean of the terms stays 0: the global ASERT keeps the level
      }
    }
    // ASERT for the next block, anchored at block 0 (L0 at height 0, time 0).
    L = L0 + (T * h - time) / TAU;
    if (h > BURN) {
      measuredBlocks++;
      measuredTime += d;
      perTable[ti].blocks++;
      perTable[ti].durations.push(d);
      perTable[ti].hopperShare += hoppersIn / Math.max(hop, 1);
      maxGap = Math.max(maxGap, d);
      // Expected pay of the round pool R = 1.
      const hp = hoppersIn ? hoppersIn / (honest + hoppersIn) : 0;
      hopperPay += hp;
      honestPay += 1 - hp;
      perTable[ti].hopperPay += hp;
      perTable[ti].honestPay += 1 - hp;
      if (!hoppersIn) hopperIdleTime += d;
    }
  }
  const rows = TABLES.map((t, i) => {
    const p = perTable[i];
    const s = p.durations.sort((a, b) => a - b);
    return {
      table: t.id,
      share_of_blocks: +(p.blocks / measuredBlocks).toFixed(3),
      mean_s: +(s.reduce((x, y) => x + y, 0) / s.length).toFixed(1),
      p99_s: +quantile(s, 0.99).toFixed(0),
      hoppers_mining: +(p.hopperShare / p.blocks).toFixed(2),
    };
  });
  const honestPerMinerPerS = honest ? honestPay / honest / measuredTime : null;
  const hopperMiningPerMinerPerS = hop ? hopperPay / hop / measuredTime : null;
  const hopperTotalPerMinerPerS = hop ? hopperMiningPerMinerPerS + (alt * hopperIdleTime) / measuredTime : null;
  return {
    name,
    mean_block_s: +(measuredTime / measuredBlocks).toFixed(1),
    longest_block_s: +maxGap.toFixed(0),
    final_L_bits: +L.toFixed(2),
    u_bits: u.map((x) => +x.toFixed(2)),
    honest_income_per_miner_per_day: honestPerMinerPerS === null ? null : +(honestPerMinerPerS * 86400).toFixed(4),
    hopper_total_per_miner_per_day: hopperTotalPerMinerPerS === null ? null : +(hopperTotalPerMinerPerS * 86400).toFixed(4),
    rows,
  };
}

const scenarios = [
  { name: 'S0 nobody hops, no fix', f: 0, rho: 1, fix: false, staleSwx: false },
  { name: 'S1 half hop, alternative income = the baseline mining income, no fix', f: 0.5, rho: 1, fix: false, staleSwx: false },
  { name: 'S2 80% hop, alternative 1.5x baseline, no fix', f: 0.8, rho: 1.5, fix: false, staleSwx: false },
  { name: 'S3 half hop (rho 1), work factor per table', f: 0.5, rho: 1, fix: true, staleSwx: false },
  { name: 'S4 80% hop (rho 1.5), work factor per table', f: 0.8, rho: 1.5, fix: true, staleSwx: false },
  { name: 'S5 as S4 but the factor of SWX-01 is stale (engine twice faster than registered)', f: 0.8, rho: 1.5, fix: true, staleSwx: true },
  { name: 'S6 as S5 plus the self-correcting term (+-4 bits, 1/64 bit per block)', f: 0.8, rho: 1.5, fix: true, staleSwx: true, adapt: true },
  { name: 'S7 no static factor, self-correcting term only (+-8 bits)', f: 0.8, rho: 1.5, fix: false, staleSwx: false, adapt: true, uClamp: 8 },
  { name: 'S8 no static factor, self-correcting term only (+-4 bits)', f: 0.8, rho: 1.5, fix: false, staleSwx: false, adapt: true, uClamp: 4 },
  { name: 'S9 as S6 with the mean of the terms kept at 0', f: 0.8, rho: 1.5, fix: true, staleSwx: true, adapt: true, norm: true },
  { name: 'S10 no static factor, terms only, mean kept at 0 (+-8 bits)', f: 0.8, rho: 1.5, fix: false, staleSwx: false, adapt: true, uClamp: 8, norm: true },
];
if (process.env.EXTRA) scenarios.push({ name: 'X0 nobody hops, self-correcting only', f: 0, rho: 1, fix: false, staleSwx: false, adapt: true, uClamp: 8 });
for (const s of scenarios) console.log(JSON.stringify(run(s)));
