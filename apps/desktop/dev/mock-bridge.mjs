// A mock of the desktop bridge for screenshots and checks of the interface (no chain, no keys): the same /invoke/<command> routes,
// with simulated miner readings, and /__mock/<what> controls to put the app in any state. Throwaway test data only.
//   node apps/desktop/dev/mock-bridge.mjs [port]
import { createServer } from "node:http";

const PORT = Number(process.argv[2] ?? 5174);
const HYBRID = "dswnm1" + "qpzry9x8gf2tvdw0s3jn54khce6mua7l".repeat(2).slice(0, 52);
const CLASSICAL = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn"; // the public all-"abandon" test wallet of the acceptance suite
const PHRASE = [...Array(23).fill("abandon"), "art"].join(" ");
const hex = (seed) => { let h = ""; let x = seed * 2654435761 >>> 0; while (h.length < 64) { x = (x * 1664525 + 1013904223) >>> 0; h += (x >>> 8).toString(16).padStart(6, "0"); } return h.slice(0, 64); };
const now = () => Math.floor(Date.now() / 1000);

const fresh = () => ({
  scenario: "running",
  config: { network: "devnet", node: "http://127.0.0.1:28546", api: "http://127.0.0.1:38550", wallet_address: HYBRID, pool: null, classical_address: CLASSICAL, payout_address: null, power: "balanced", theme: "ink", onboarded: true, benchmark: 48200 },
  wallet: { exists: true, unlocked: false, address: HYBRID, classical_address: CLASSICAL, payout_only: null },
  running: true, started: now(), attempts: 412_000, shares: 9, verified: 8, blocks: 0, last: null,
  height: 1_240, table: [3011, 1], bits: 1_441_792,
  gpus: true, nodeDown: false, pausedHeat: false, error: null, noEarnings: false, noLogs: false, classicalFunds: true,
  devSettings: { cpu_temp_limit_c: 85, gpu_enabled: true, gpu_power_limit_w: 180, gpu_temp_limit_c: 83 },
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
  pool: () => ({ config: { ...fresh().config, pool: "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn", node: "http://127.0.0.1:28556" } }),
  unlocked: () => ({ wallet: { ...fresh().wallet, unlocked: true } }),
};

const rate = () => (S.running && !S.pausedHeat && !S.error ? Math.round(47_000 + 2_800 * Math.sin(Date.now() / 3_700) + 900 * Math.sin(Date.now() / 710) + (Math.random() - 0.5) * 700) : 0);
let lastTick = Date.now();
setInterval(() => {
  const dt = (Date.now() - lastTick) / 1000; lastTick = Date.now();
  if (S.running && !S.pausedHeat && !S.error) { S.attempts += Math.round(rate() * dt); if (Math.random() < dt / 11) { S.shares++; if (Math.random() < 0.9) S.verified++; } }
}, 500);

const minerStatus = () => ({
  running: S.running && !S.error, network: S.running ? "devnet" : null, payout: S.config.wallet_address, height: S.running ? S.height : null,
  table: S.running ? S.table : null, difficulty_bits: S.running ? S.bits : null, mining_table: S.running, attempts_per_second: S.running ? rate() : 0, attempts: S.attempts,
  shares: S.shares, shares_verified: S.verified, blocks: S.blocks, last_block_unix: S.last?.unix ?? null, last_block_height: S.last?.height ?? null, last_block_hash: S.last?.hash ?? null, last_block_table: S.last?.table ?? null, error: S.error,
});
const state = () => ({ config: S.config, wallet: S.wallet, miner: minerStatus(), cores: 8 });
const acct = (address, balance, spendable) => ({ address, balance, spendable, nonce: 3 });
const tx = (i, kind, sender, recipient, amount) => ({ id: hex(900 + i), height: 1200 - i * 17, sender, fee: 12_300, kind, recipient, amount });

function earnings() {
  if (S.noEarnings) return { address: HYBRID, rewards: { blocks: [], shares: [] }, txs: [], tables: [] };
  const blocks = [], shares = [];
  const day = 86_400;
  for (let d = 0; d < 24; d++) {
    const t = now() - d * day - 3600 * ((d * 7) % 20);
    if (d % 5 === 2) blocks.push({ height: 1200 - d * 40, hash: hex(d + 1), timestamp: t, table_id: [3011, 1002, 5004, 7001, 2008][d % 5], reward: 1_500_000_000, fees: 24_600 });
    for (let k = 0; k < 2 + (d % 3); k++) shares.push({ height: 1195 - d * 40 - k * 3, timestamp: t - k * 900, shares: 2 + k, paid: 24, per_share: 52_000_000, amount: (2 + k) * 52_000_000 });
  }
  return { address: HYBRID, rewards: { blocks, shares }, txs: [], tables: [3011, 1002, 5004, 7001, 2008].map((id) => ({ table_id: id, code: "T" + id, family: ["water", "earth", "energy", "life", "space"][id % 5] })) };
}

const LOGS = [
  "2026-12-12T09:00:01Z INFO miner started on devnet with 4 threads",
  "2026-12-12T09:00:02Z INFO connected to http://127.0.0.1:28546, height 1240",
  "2026-12-12T09:00:20Z INFO table 3011 v1 drawn for block 1240",
  "2026-12-12T09:02:41Z INFO share sent, accepted by the node",
  "2026-12-12T09:07:02Z WARN node answered slowly (2.4 s); retrying",
  "2026-12-12T09:11:33Z INFO share sent, accepted by the node",
  "2026-12-12T09:14:10Z WARN paused: processor at 87 C, limit 85 C",
  "2026-12-12T09:15:44Z INFO resumed: processor at 80 C",
  "2026-12-12T09:21:09Z ERROR could not send a share: connection reset by peer",
  "2026-12-12T09:21:14Z INFO reconnecting to http://127.0.0.1:28546",
  "2026-12-12T09:21:15Z INFO share sent, accepted by the node",
];

const devices = () => ({
  cpu: { name: "AMD Ryzen 7 5800X 8-Core Processor", cores: 8, threads: 4, attempts_per_second: S.running ? rate() : 0, temperature_c: S.pausedHeat ? 88 : S.running ? 71 : 42, engine: "Reference engine" },
  gpus: S.gpus ? [{ name: "NVIDIA GeForce RTX 4070", vendor: "NVIDIA", temperature_c: 64, power_w: 118, fan_percent: 46, utilization_percent: S.running ? 93 : 2, memory_mb: 12282, driver: "566.14", engine: null }] : [],
  settings: S.devSettings, paused_for_heat: S.pausedHeat, mining: S.running && !S.error,
});

const handlers = {
  state: () => state(),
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
  benchmark: () => new Promise((r) => setTimeout(() => r({ attempts_per_second: 48_200, threads: 4, table: "Hydrology and water" }), 2500)),
  connection_health: () => ({ api: S.nodeDown ? { ok: false, error: "connection refused" } : { ok: true, height: 1238 }, node: S.nodeDown ? { ok: false, error: "connection refused" } : { ok: true, network: "devnet", height: 1240 } }),
  logs: () => ({ lines: S.noLogs ? [] : LOGS }),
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
