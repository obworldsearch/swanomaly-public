// A mock of the desktop bridge for screenshots and checks of the interface (no chain, no keys): the same /invoke/<command> routes,
// with simulated miner readings, and /__mock/<what> controls to put the app in any state. Throwaway test data only.
//   node apps/desktop/dev/mock-bridge.mjs [port]
import { createServer } from "node:http";

const PORT = Number(process.argv[2] ?? 5174);
const HYBRID = "swnm1" + "qpzry9x8gf2tvdw0s3jn54khce6mua7l".repeat(2).slice(0, 52);
const CLASSICAL = "swnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn"; // a throw-away look-alike (not a valid checksum): the screens only check the prefix
const PHRASE = [...Array(23).fill("abandon"), "art"].join(" ");
const hex = (seed) => { let h = ""; let x = seed * 2654435761 >>> 0; while (h.length < 64) { x = (x * 1664525 + 1013904223) >>> 0; h += (x >>> 8).toString(16).padStart(6, "0"); } return h.slice(0, 64); };
const now = () => Math.floor(Date.now() / 1000);

const fresh = () => ({
  scenario: "running",
  config: { network: "mainnet", node: "http://localhost:28546", api: "http://localhost:38550", wallet_address: HYBRID, pool: null, classical_address: CLASSICAL, payout_address: null, local_node: false, mine_at_sign_in: false, help_network: false, help_manual: false, help_port: 18600, help_max_peers: 16, help_upload_mb: 200, power: "balanced", theme: "ink", onboarded: true, benchmark: 48200 },
  wallet: { exists: true, unlocked: false, address: HYBRID, classical_address: CLASSICAL, payout_only: null },
  running: true, started: now(), attempts: 412_000, shares: 9, verified: 8, blocks: 0, last: null,
  height: 3_000, table: [1003, 1], bits: 1_441_792, ai: "scored", engine: "mixed",
  gpus: true, nodeDown: false, pausedHeat: false, error: null, noEarnings: false, noLogs: false, classicalFunds: true,
  devSettings: { cpu_enabled: true, cpu_temp_limit_c: 85, gpu_enabled: true, gpu_power_limit_w: 180, gpu_temp_limit_c: 83 },
});
let S = fresh();

const scenarios = {
  running: () => ({}),
  "first-run": () => ({ config: { ...fresh().config, onboarded: false, wallet_address: null, classical_address: null, benchmark: null }, wallet: { exists: false, unlocked: false, address: null, classical_address: null, payout_only: null }, running: false, attempts: 0, shares: 0, verified: 0 }),
  stopped: () => ({ running: false }),
  paused: () => ({ pausedHeat: true }),
  error: () => ({ running: false, error: "the node refused the connection: connection refused (os error 111)" }),
  "node-down": () => ({ nodeDown: true }),
  "no-gpu": () => ({ gpus: false }),
  "no-payout": () => ({ running: false, config: { ...fresh().config, wallet_address: null, classical_address: null }, wallet: { exists: false, unlocked: false, address: null, classical_address: null, payout_only: null }, attempts: 0, shares: 0, verified: 0 }),
  empty: () => ({ noEarnings: true, noLogs: true, classicalFunds: false, blocks: 0 }),
  paper: () => ({ config: { ...fresh().config, theme: "paper" } }),
  pool: () => ({ config: { ...fresh().config, pool: "swnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn", node: "http://localhost:28556" } }),
  "no-gpu-engine": () => ({ engine: "no-gpu-engine" }),
  "gpu-engine": () => ({ engine: "gpu" }),
  "cpu-gpu": () => ({ devSettings: { ...fresh().devSettings, simultaneous: true } }),
  "two-cards": () => ({ twoCards: true, devSettings: { ...fresh().devSettings, simultaneous: true, gpus_off: 2, cpu_threads: 6 } }),
  "card-only": () => ({ engine: "card-only", devSettings: { ...fresh().devSettings, cpu_enabled: false }, table: [8006, 1] }),
  "ai-waiting": () => ({ ai: "waiting", height: 340, attempts: 90_000, shares: 2, verified: 2 }),
  "ai-before": () => ({ ai: "before", height: 60, attempts: 12_000, shares: 0, verified: 0 }),
  "ai-down": () => ({ ai: "down" }),
  "ai-one-window": () => ({ ai: "one-window", height: 1_240 }),
  "eighth-task": () => ({ eighth: true }),
  "test-build": () => ({ testNetwork: true, config: { ...fresh().config, local_node: true } }),
  testnet: () => ({ config: { ...fresh().config, network: "testnet", wallet_address: "tswnm1" + HYBRID.slice(5), classical_address: "tswnm1" + CLASSICAL.slice(5) }, ai: "testnet", table: [1011, 1], height: 5_200 }),
  unlocked: () => ({ wallet: { ...fresh().wallet, unlocked: true } }),
};

const rate = () => (S.running && !S.pausedHeat && !S.error ? Math.round(47_000 + 2_800 * Math.sin(Date.now() / 3_700) + 900 * Math.sin(Date.now() / 710) + (Math.random() - 0.5) * 700) : 0);
let lastTick = Date.now();
setInterval(() => {
  const dt = (Date.now() - lastTick) / 1000; lastTick = Date.now();
  if (S.running && !S.pausedHeat && !S.error) { S.attempts += Math.round(rate() * dt); if (Math.random() < dt / 11) { S.shares++; if (Math.random() < 0.9) S.verified++; } }
}, 500);

const minerStatus = () => ({
  running: S.running && !S.error, network: S.running ? S.config.network : null, payout: S.config.wallet_address, height: S.running ? S.height : null,
  table: S.running ? S.table : null, difficulty_bits: S.running ? S.bits : null, mining_table: S.running && S.engine !== "card-only", loading_engine: false, attempts_per_second: S.running ? rate() : 0, attempts: S.attempts,
  shares: S.shares, shares_verified: S.verified, blocks: S.blocks, last_block_unix: S.last?.unix ?? null, last_block_height: S.last?.height ?? null, last_block_hash: S.last?.hash ?? null, last_block_table: S.last?.table ?? null, error: S.error,
});
const localNodeStatus = () => null;
const state = () => ({ test_network: Boolean(S.testNetwork), start_with_windows: Boolean(S.startWithWindows), config: S.config, wallet: S.wallet, miner: minerStatus(), cores: 8, mainnet: { open: true, missing: [], node: "http://localhost:28546", api: "http://localhost:38550" } });
const PREFIX = { mainnet: "swnm", testnet: "tswnm", devnet: "dswnm" };
const acct = (address, balance, spendable) => ({ address, balance, spendable, nonce: 3 });
const tx = (i, kind, sender, recipient, amount) => ({ id: hex(900 + i), height: 1200 - i * 17, sender, fee: 12_300, kind, recipient, amount });

function earnings() {
  if (S.noEarnings) return { address: HYBRID, rewards: { blocks: [], shares: [] }, txs: [], tables: [] };
  const blocks = [], shares = [];
  const day = 86_400;
  for (let d = 0; d < 24; d++) {
    const t = now() - d * day - 3600 * ((d * 7) % 20);
    if (d % 5 === 2) blocks.push({ height: 1200 - d * 40, hash: hex(d + 1), timestamp: t, table_id: LAUNCH[d % 7][0], reward: 1_500_000_000, fees: 24_600 });
    for (let k = 0; k < 2 + (d % 3); k++) shares.push({ height: 1195 - d * 40 - k * 3, timestamp: t - k * 900, shares: 2 + k, paid: 24, per_share: 52_000_000, amount: (2 + k) * 52_000_000 });
  }
  return { address: HYBRID, rewards: { blocks, shares }, txs: [], tables: LAUNCH.map(([id, code, family]) => ({ table_id: id, code, family })) };
}

const LAUNCH = [[1003, "ATM-03", "ATM"], [1004, "ATM-04", "ATM"], [9001, "SWX-01", "SWX"], [9004, "SWX-04", "SWX"], [8006, "SPA-06", "SPA"], [15001, "FIN-01", "FIN"], [23012, "PHY-12", "PHY"]];
const TESTNET_IDS = [[1011, "ATM-11"], [1003, "ATM-03"], [1004, "ATM-04"], [4001, "OCE-01"], [9001, "SWX-01"], [6008, "GEO-08"], [10001, "ENE-01"], [14001, "CYB-01"], [8002, "SPA-02"], [24002, "MTH-02"], [15001, "FIN-01"], [23012, "PHY-12"]];
// Demo numbers for the screens only (not measurements of anything): steps per table, and a skill per closed window.
const STEPS = { 1003: 412, 1004: 389, 9001: 401, 9004: 377, 8006: 395, 15001: 430, 23012: 406 };
const SKILL = { 1003: [0.031, 0.052, 0.067, 0.083], 1004: [0.018, 0.029, 0.036, 0.042], 9001: [0.044, 0.051, 0.058, 0.06], 9004: [0.61, 0.628, 0.641, 0.653], 8006: [0.35, 0.381, 0.397, 0.402], 15001: [0.011, -0.004, -0.009, -0.012], 23012: [0.021, 0.027, 0.029, 0.031] };
const six = (v) => (v < 0 ? "-" : "") + Math.abs(v).toFixed(6);
const windowOf = (w, skill) => ({ window: w, first_version: 1, model_version: 300, scored_runs: skill === null ? 0 : 120, brier: skill === null ? null : six(0.2 * (1 - skill)), baseline_brier: skill === null ? null : six(0.2), skill: skill === null ? null : six(skill) });
function aiData() {
  if (S.ai === "down") throw new Error("the API answered 404: /v1/ai");
  const tableIds = S.ai === "testnet" ? TESTNET_IDS.map(([id, code]) => [id, code]) : LAUNCH.map(([id, code]) => [id, code]);
  const closed = Math.max(0, Math.floor(S.height / 720));
  const models = tableIds.map(([id, code], i) => {
    const steps = S.ai === "before" ? 0 : S.ai === "waiting" ? 6 + i : (STEPS[id] ?? 200 + i * 13) + (S.ai === "scored" || S.ai === "testnet" ? S.blocks : 0);
    const series = SKILL[id] ?? [0.02 + i * 0.004, 0.03 + i * 0.004, 0.035 + i * 0.004, 0.04 + i * 0.004];
    const last = S.ai === "scored" || S.ai === "testnet" ? windowOf(closed - 1, series[Math.min(series.length, closed) - 1]) : S.ai === "one-window" ? windowOf(0, series[0]) : null;
    return { table_id: id, code, version: steps, task_version: 1, k: 4, h: 2, model_hash: hex(id).slice(0, 64), open_window: windowOf(closed, null), last_frozen: last };
  });
  const history = S.ai === "scored" || S.ai === "testnet" ? { recorded_from_height: 600, persisted: true, window_blocks: 720, models: tableIds.map(([id, code], i) => ({ table_id: id, code, windows: (SKILL[id] ?? [0.02, 0.03, 0.035, 0.04]).slice(0, Math.max(1, closed)).map((s, w) => windowOf(w, s)) })) } : null;
  if (S.eighth) models.push({ table_id: 8010, code: "SPA-10", version: S.height - 100, task_version: 1, k: 4, h: 2, model_hash: hex(8010).slice(0, 64), training_only: true, open_window: windowOf(closed, null), last_frozen: null });
  return { ai: { height: S.height, training_start_height: 100, window_blocks: 720, first_scored_height: 720, models }, history };
}

// The miner's own log lines when it picks an engine for a table (the format of its tracing output).
function engineLines() {
  const stamp = new Date().toISOString().replace("Z", "000Z");
  const l = (level, msg, id) => stamp + "  " + level + " swanomaly_miner: " + msg + " table=" + id;
  const out = [];
  for (const [id] of LAUNCH) {
    if (S.engine === "no-gpu-engine") { out.push(l("WARN", "the package has no CUDA engine for this host; mining on the CPU", id)); out.push(l("INFO", "engine loaded from package", id)); }
    else if (S.engine === "card-only") out.push(l("WARN", "the package has no CUDA engine for this host and processor mining is turned off: this table is not mined", id));
    else if (S.engine === "gpu") out.push(l("INFO", "mining on the GPU", id));
    else if (id === 8006) { out.push(l("WARN", "the package has no CUDA engine for this host; mining on the CPU", id)); out.push(l("INFO", "engine loaded from package", id)); }
    else if (id === 15001) out.push(l("INFO", "the CPU engine is faster than the GPU engine for this table; mining on the CPU", id));
    else out.push(l("INFO", "mining on the GPU", id));
  }
  return out;
}

// Timestamps are computed from the clock: the file holds no calendar date.
const ago = (s) => new Date(Date.now() - s * 1000).toISOString().replace(/\.\d+Z$/, "Z");
const LOGS = [
  [1200, "INFO miner started on mainnet with 4 threads"],
  [1198, "INFO connected to http://localhost:28546, height 2998"],
  [1180, "INFO table 1003 v1 drawn for block 2999"],
  [1040, "INFO share sent, accepted by the node"],
  [780, "WARN node answered slowly (2.4 s); retrying"],
  [540, "INFO share sent, accepted by the node"],
  [400, "WARN paused: processor at 87 C, limit 85 C"],
  [330, "INFO resumed: processor at 80 C"],
  [120, "ERROR could not send a share: connection reset by peer"],
  [115, "INFO reconnecting to http://localhost:28546"],
  [114, "INFO share sent, accepted by the node"],
].map(([s, text]) => ago(s) + " " + text);

const devices = () => ({
  cpu: { name: "AMD Ryzen 7 5800X 8-Core Processor", cores: 8, threads: 4, attempts_per_second: S.running ? rate() : 0, temperature_c: S.pausedHeat ? 88 : S.running ? 71 : 42, engine: "ATM-11 v1 (built-in reference engine)" },
  gpus: S.gpus ? [{ name: "NVIDIA GeForce RTX 4070", vendor: "NVIDIA", temperature_c: 64, power_w: 118, fan_percent: 46, utilization_percent: S.running ? 93 : 2, memory_mb: 12282, driver: "566.14", engine: null }, ...(S.twoCards ? [{ name: "NVIDIA GeForce RTX 4060", vendor: "NVIDIA", temperature_c: 48, power_w: 14, fan_percent: 30, utilization_percent: 1, memory_mb: 8188, driver: "566.14", engine: null }] : [])] : [],
  settings: S.devSettings, paused_for_heat: S.pausedHeat, mining: S.running && !S.error,
  device_rates: S.running ? [{ device: "cpu", attempts_per_second: rate() }, ...(S.gpus && S.devSettings.simultaneous ? [{ device: "gpu0", attempts_per_second: rate() * 12 }] : [])] : [],
  attempts_per_second: S.running ? rate() * (S.gpus && S.devSettings.simultaneous ? 13 : 1) : 0,
});

const handlers = {
  state: () => state(),
  autostart_set: (a) => { S.startWithWindows = a.on; return state(); },
  config_save: (a) => { S.config = { ...S.config, ...a, wallet_address: S.config.wallet_address, payout_address: S.config.payout_address, classical_address: S.config.classical_address }; return state(); },
  wallet_new_phrase: () => ({ phrase: PHRASE }),
  wallet_store: () => { S.wallet = { exists: true, unlocked: true, address: HYBRID, classical_address: CLASSICAL, payout_only: null }; S.config = { ...S.config, wallet_address: HYBRID, classical_address: CLASSICAL }; return state(); },
  wallet_payout_only: (a) => { S.wallet = { ...S.wallet, payout_only: a.address || null }; S.config = { ...S.config, payout_address: a.address || null }; return state(); },
  wallet_unlock: (a) => { if (a.password !== "test-password-123") throw new Error("wrong password"); S.wallet.unlocked = true; return state(); },
  wallet_lock: () => { S.wallet.unlocked = false; return state(); },
  wallet_reveal: (a) => { if (a.password !== "test-password-123") throw new Error("wrong password"); return { phrase: PHRASE }; },
  wallet_forget: () => state(),
  wallet_quantum: () => ({ phase: "none", create_fee: "9800000", update_fee: "9800000", spendable: "10000000000" }),
  wallet_quantum_convert: () => ({ phase: "hybrid" }),
  wallet_overview: () => ({
    account: acct(HYBRID, 48_250_000_000, 47_100_000_000), history: [tx(0, "transfer", CLASSICAL, HYBRID, 2_500_000_000), tx(1, "transfer", HYBRID, CLASSICAL, 1_000_000_000), tx(2, "block_reward", "", HYBRID, 1_500_000_000)],
    classical: S.classicalFunds ? { address: CLASSICAL, account: acct(CLASSICAL, 3_000_000_000, 3_000_000_000), history: [tx(3, "transfer", HYBRID, CLASSICAL, 3_000_000_000)] } : { address: CLASSICAL, account: acct(CLASSICAL, 0, 0), history: [] },
  }),
  wallet_cost: () => ({ hybrid: { bytes: 3_420, fee: 34_200 }, classical: { bytes: 248, fee: 2_480 } }),
  wallet_quote: (a) => ({ fee: "34200", total: String(BigInt(a.amount) + 34200n), amount: a.amount, bytes: 3_420 }),
  wallet_send: () => ({ id: hex(4242), fee: "34200" }),
  wallet_sweep_quote: () => ({ fee: "2480", total: "3000000000", amount: "2999997520", bytes: 248 }),
  wallet_sweep: () => ({ id: hex(4243), fee: "2480", amount: "2999997520" }),
  miner_start: () => { if (!S.wallet.address && !S.wallet.payout_only) throw new Error("no payout address: create a wallet first"); S.running = true; S.error = null; return state(); },
  miner_stop: () => { S.running = false; return state(); },
  miner_status: () => minerStatus(),
  local_node_status: () => localNodeStatus(),
  benchmark: () => new Promise((r) => setTimeout(() => r({ attempts_per_second: 48_200, threads: 4, table: "ATM-11 v1" }), 2500)),
  connection_health: () => ({ api: S.nodeDown ? { ok: false, error: "connection refused" } : { ok: true, height: S.height - 2 }, node: S.nodeDown ? { ok: false, error: "connection refused" } : { ok: true, network: PREFIX[S.config.network], height: S.height } }),
  logs: () => ({ lines: S.noLogs ? [] : [...LOGS, ...engineLines()] }),
  ai: () => aiData(),
  devices: () => devices(),
  devices_save: (a) => { S.devSettings = a; return devices(); },
  earnings: () => earnings(),
  export_save: (a) => ({ path: "C:\\Users\\miner\\Downloads\\" + a.name }),
  update_check: () => ({ current: "0.1.0", available: null }),
};

createServer((req, res) => {
  const send = (code, body) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(body)); };
  let raw = "";
  req.on("data", (c) => (raw += c));
  req.on("end", async () => {
    try {
      const url = new URL(req.url ?? "/", "http://x");
      const args = raw ? JSON.parse(raw) : null;
      if (url.pathname.startsWith("/__mock/")) {
        const what = url.pathname.slice(8);
        if (what === "scenario") { S = { ...fresh(), ...scenarios[args.name]() }; if (args.theme) S.config = { ...S.config, theme: args.theme }; return send(200, { ok: true, scenario: args.name }); }
        if (what === "block") { S.blocks++; S.last = { unix: now(), height: S.height + S.blocks, hash: hex(77 + S.blocks), table: S.table[0] }; return send(200, { ok: true }); }
        if (what === "set") { Object.assign(S, args); return send(200, { ok: true }); }
        return send(404, { error: "unknown control" });
      }
      const cmd = url.pathname.replace(/^\/invoke\//, "");
      const h = handlers[cmd];
      if (!h) return send(404, { error: `unknown command ${cmd}` });
      send(200, await h(args ?? {}));
    } catch (e) {
      send(400, { error: e instanceof Error ? e.message : String(e) });
    }
  });
}).listen(PORT, "127.0.0.1", () => console.log(`mock desktop bridge on ${PORT}`));
