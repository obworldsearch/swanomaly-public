// Typed commands to the Rust core (swanomaly-desktop-core, ADR 0043). Inside the app they go through
// Tauri's IPC; in a browser during development, through the local bridge (swanomaly-desktop-bridge).
import { invoke } from "@tauri-apps/api/core";

import { type AiData, parseAiData } from "./ai-view.ts";

export type Network = "devnet" | "testnet" | "mainnet";
export type Power = "quiet" | "balanced" | "max";

export interface Config {
  network: Network;
  node: string;
  api: string;
  /** The primary (hybrid, version 0x01) address of the wallet. */
  wallet_address: string | null;
  /** Address of the pool the miner works for; `null` mines solo. In pool mode `node` is the pool's endpoint. */
  pool: string | null;
  /** The classical (version 0x00) address of the same account. */
  classical_address: string | null;
  payout_address: string | null;
  /** Run a full node on this computer and mine on it instead of on `node` (solo only). */
  local_node: boolean;
  /** "Help the network": other nodes may connect to the node on this computer. Off unless the user turned it on. */
  help_network: boolean;
  /** The port is forwarded on the router by hand; otherwise the app asks the router (UPnP). */
  help_manual: boolean;
  help_port: number;
  help_max_peers: number;
  help_upload_mb: number;
  /** When Windows starts the app, resume mining if it was on. Off unless the user ticked it. */
  mine_at_sign_in: boolean;
  power: Power;
  theme: "ink" | "paper";
  onboarded: boolean;
  benchmark: number | null;
}

export interface MinerStatus {
  running: boolean;
  network: string | null;
  payout: string | null;
  height: number | null;
  table: [number, number] | null;
  difficulty_bits: number | null;
  mining_table: boolean;
  /** The engine of the current table is being fetched and checked. */
  loading_engine: boolean;
  attempts_per_second: number;
  attempts: number;
  shares: number;
  shares_verified: number;
  blocks: number;
  last_block_unix: number | null;
  last_block_height: number | null;
  last_block_hash: string | null;
  last_block_table: number | null;
  error: string | null;
}

/** The local node's figures; absent (`null`) when mining does not run on one. */
export interface LocalNode {
  state: "starting" | "no_peers" | "syncing" | "synced" | "stopped";
  height: number;
  best_height: number;
  peers: number;
  /** Mining goes through the remote node meanwhile: the own node is catching up, out of step or not running. */
  fallback?: boolean;
  /** With "Help the network": where the request to be reachable stands; empty otherwise. */
  reach?: string;
}

export interface State {
  /** The app starts when the user signs in to Windows; `null` or absent where this is not offered. */
  start_with_windows?: boolean | null;
  local_node?: LocalNode | null;
  /** The download carries a node and its network. */
  own_node_available?: boolean;
  config: Config;
  wallet: { exists: boolean; unlocked: boolean; address: string | null; classical_address: string | null; payout_only: string | null };
  miner: MinerStatus;
  cores: number;
  /** Whether this build can join the mainnet: open only when every launch value is set; `missing` says what is not, in plain words. */
  mainnet: MainnetInfo;
  /** This download carries a test network: its coins have no value and it is not the public chain. */
  test_network?: boolean;
}

export interface MainnetInfo {
  open: boolean;
  missing: string[];
  node: string | null;
  api: string | null;
}

export interface Account {
  address: string;
  balance: number;
  spendable: number;
  nonce: number;
  /** The account has a multisig policy (after the conversion to a hybrid key, ADR 0134). */
  multisig?: boolean;
}

export interface Tx {
  id: string;
  height: number;
  sender: string;
  fee: number;
  kind: string;
  recipient: string | null;
  amount: number | null;
}

/** The account that pays: the hybrid account, or the classical one chosen in Advanced. */
export type AccountKind = "hybrid" | "classical";

/** Size and network fee of a payment with an empty memo, from the consensus fee rule (cygnets). */
export interface PaymentCost {
  bytes: number;
  fee: number;
}

export interface PaymentCosts {
  hybrid: PaymentCost;
  classical: PaymentCost;
}

/** Both accounts of the wallet: the hybrid one (primary) and, when it exists, the classical one. */
export interface Overview {
  account: Account;
  history: Tx[];
  classical: { address: string; account: Account; history: Tx[] } | null;
}

export interface Quote {
  fee: string;
  total: string;
  amount: string;
  bytes: number;
}

export type QuantumPhase = "none" | "created" | "hybrid";

/** A signed link of a testnet address to a mainnet address: public data only. */
export interface LinkClaim {
  testnet_address: string;
  mainnet_address: string;
  public_key: string;
  signature: string;
}

export interface LinkResult {
  claim: LinkClaim;
  /** Where the claim file was saved. */
  path: string;
}

export interface Quantum {
  phase: QuantumPhase;
  /** Network fee of each conversion step, in cygnets (decimal strings). */
  create_fee: string;
  update_fee: string;
  spendable: string;
}

export interface DeviceSettings {
  /** The processor mines. Off only together with the graphics card (the card then mines alone). */
  cpu_enabled: boolean;
  cpu_temp_limit_c: number;
  gpu_enabled: boolean;
  gpu_power_limit_w: number | null;
  gpu_temp_limit_c: number;
  /** The processor and the cards mine at the same time; otherwise, with both on, each table goes to what measures fastest. */
  simultaneous?: boolean;
  /** Cards turned off: bit i for the NVIDIA card of index i. */
  gpus_off?: number;
  /** Processor threads; 0 follows the power profile. */
  cpu_threads?: number;
}

/** The rate of one device that mines the current table: `cpu`, or `gpu<index>`. */
export interface DeviceRate {
  device: string;
  attempts_per_second: number;
}

export interface CpuInfo {
  name: string;
  cores: number;
  threads: number;
  attempts_per_second: number;
  temperature_c: number | null;
  engine: string;
}

export interface GpuInfo {
  name: string;
  vendor: string;
  temperature_c: number | null;
  power_w: number | null;
  fan_percent: number | null;
  utilization_percent: number | null;
  memory_mb: number | null;
  driver: string | null;
  engine: string | null;
}

export interface Devices {
  cpu: CpuInfo;
  gpus: GpuInfo[];
  settings: DeviceSettings;
  paused_for_heat: boolean;
  /** Each device that mines now, and all of them together. */
  device_rates?: DeviceRate[];
  attempts_per_second?: number;
  mining: boolean;
}

export interface Rewards {
  blocks: { height: number; hash: string; timestamp: number; table_id: number; reward: number; fees: number; listing_reward?: number }[];
  shares: { height: number; timestamp: number; shares: number; paid: number; per_share: number; amount: number }[];
}

export interface EarningsData {
  address: string;
  rewards: Rewards;
  txs: Tx[];
  tables: { table_id: number; code: string; family: string }[];
}

export type Export = { name: string; text: string } | { name: string; base64: string };

export interface UpdateInfo {
  current: string;
  available: { version: string; date: string | null; notes: string | null } | null;
}

export type Health = {
  api: { ok: true; height: number } | { ok: false; error: string };
  node: { ok: true; network: string; height: number } | { ok: false; error: string };
};

/** The user's choices for the optional scientific computing (all off until turned on). */
export interface ScienceSettings {
  enabled: boolean;
  /** Version of the consent text accepted; 0 for none. */
  consent: number;
  /** Empty: the official science server. */
  hub_url: string;
  /** Empty: no link to a Discovery Explorer. */
  explorer_url: string;
  cpu_threads: number;
  cpu_percent: number;
  gpu: boolean;
  gpu_percent: number;
  memory_mb: number;
  network_mb_per_day: number;
}

export type ScienceState = "off" | "connecting" | "computing" | "waiting" | "paused" | "unreachable" | "stopped";

export interface ScienceView {
  settings: ScienceSettings;
  hub: string;
  official_hub: string;
  consent_text: string;
  consent_version: number;
  status: {
    state: ScienceState;
    detail: string;
    task: string | null;
    domain: string | null;
    purpose: string | null;
    device: string | null;
    done: number;
    count: number;
  };
  history: {
    accepted: number;
    refused: number;
    candidates: number;
    tasks: Record<string, { domain: string; purpose: string; accepted: number; refused: number }>;
    entries: Array<{ unix: number; task: string; domain: string; device: string; candidates: number; verdict: string; seconds: number }>;
    day: number;
    day_bytes: number;
    total_bytes: number;
    /** What the server measured, per device, since it last started. */
    /** The server's figures for all volunteers, as last read: identities are pseudonyms, not people. */
    collective: { since: number | null; identities: number; active: number; returned: number; validated: number } | null;
    measured: Record<string, { units: number; accepted: number; refused: number; champions: number; tasks: Record<string, { units: number; accepted: number; champions: number; gain_ppm: number }> }>;
  };
  identifiers: Array<{ device: string; public_id: string }>;
  statistics_link: string | null;
  cores: number;
  gpu_available: boolean;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}



async function call<T>(cmd: string, args: unknown = null): Promise<T> {
  if (typeof window !== "undefined" && window.__TAURI_INTERNALS__) {
    return invoke<T>("call", { cmd, args });
  }
  const r = await fetch(`/invoke/${cmd}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(args) });
  const body = (await r.json()) as T & { error?: string };
  if (!r.ok) throw new Error(body.error ?? `bridge answered ${r.status}`);
  return body;
}

/** Errors from Tauri arrive as plain strings. */
export function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export const commands = {
  state: () => call<State>("state"),
  saveConfig: (c: Config) => call<State>("config_save", c),
  newPhrase: () => call<{ phrase: string }>("wallet_new_phrase"),
  storeWallet: (phrase: string, password: string) => call<State>("wallet_store", { phrase, password }),
  payoutOnly: (address: string) => call<State>("wallet_payout_only", { address }),
  /** Forgets the payout address: the miner pays the wallet again. */
  clearPayout: () => call<State>("wallet_payout_only", { address: "" }),
  unlock: (password: string) => call<State>("wallet_unlock", { password }),
  lock: () => call<State>("wallet_lock"),
  reveal: (password: string) => call<{ phrase: string }>("wallet_reveal", { password }),
  forget: () => call<State>("wallet_forget"),
  /** Signs the link of a testnet address to the mainnet address to be paid by the testnet program (ADR 0147); saves a file. */
  link: (mainnetAddress: string, testnetAddress: string | null) =>
    call<LinkResult>("wallet_link", { mainnet_address: mainnetAddress, testnet_address: testnetAddress }),
  /** Conversion of the wallet account to a hybrid Ed25519 + ML-DSA-65 key (ADR 0134). */
  quantum: () => call<Quantum>("wallet_quantum"),
  quantumConvert: () => call<{ phase: QuantumPhase }>("wallet_quantum_convert"),
  overview: () => call<Overview>("wallet_overview"),
  /** Size and fee of a payment per account kind, from the fee rule; needs no wallet. */
  cost: () => call<PaymentCosts>("wallet_cost"),
  quote: (to: string, amount: bigint, memo: string, from: AccountKind = "hybrid") => call<Quote>("wallet_quote", { to, amount: amount.toString(), memo, from }),
  send: (to: string, amount: bigint, memo: string, from: AccountKind = "hybrid") => call<{ id: string; fee: string }>("wallet_send", { to, amount: amount.toString(), memo, from }),
  /** Quote and send of everything the classical account can spend, to the hybrid address. */
  sweepQuote: () => call<Quote>("wallet_sweep_quote"),
  sweep: () => call<{ id: string; fee: string; amount: string }>("wallet_sweep"),
  setStartWithWindows: (on: boolean) => call<State>("autostart_set", { on }),
  startMiner: () => call<State>("miner_start"),
  stopMiner: () => call<State>("miner_stop"),
  minerStatus: () => call<MinerStatus>("miner_status"),
  localNode: () => call<LocalNode | null>("local_node_status"),
  benchmark: (seconds: number) => call<{ attempts_per_second: number; threads: number; table: string }>("benchmark", { seconds }),
  health: () => call<Health>("connection_health"),
  logs: () => call<{ lines: string[] }>("logs"),
  devices: () => call<Devices>("devices"),
  saveDevices: (s: DeviceSettings) => call<Devices>("devices_save", s),
  earnings: () => call<EarningsData>("earnings"),
  science: () => call<ScienceView>("science_state"),
  saveScience: (s: ScienceSettings) => call<ScienceView>("science_save", s),
  forgetScience: () => call<ScienceView>("science_forget"),
  /** The AI models trained by the blocks (GET /v1/ai, and the history of closed windows when the API has it); null when the answer is not the expected shape. */
  ai: () => call<unknown>("ai").then(parseAiData),
  /** Saves a file to the Downloads folder; resolves to its path. */
  exportFile: (e: Export) => call<{ path: string }>("export_save", e),
  /** Checks the update endpoint; only the installed app can (the shell answers it, not the core). */
  updateCheck: () => call<UpdateInfo>("update_check"),
  updateInstall: () => call<{ installed: string }>("update_install"),
};

/** Whether the screens run inside the installed app (Tauri), not the development bridge. */
export function insideApp(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}
