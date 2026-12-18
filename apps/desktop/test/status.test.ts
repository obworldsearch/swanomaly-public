// What the miner is doing, in one answer, and the plain sentence of every state that needs attention.
import assert from "node:assert/strict";
import { test } from "node:test";

import { explainError } from "../src/advice.ts";
import type { Health, MinerStatus } from "../src/commands.ts";
import { type StatusInput, deriveStatus, otherNetwork } from "../src/status.ts";

const MINER: MinerStatus = {
  running: true, network: "devnet", payout: "dswnm1x", height: 120, table: [3011, 1], difficulty_bits: 1_441_792, mining_table: true,
  attempts_per_second: 48_200, attempts: 9_000, shares: 12, shares_verified: 11, blocks: 1, last_block_unix: 1_800_000_000, last_block_height: 118,
  last_block_hash: "ab".repeat(32), last_block_table: 3011, error: null,
};
const OK: Health = { api: { ok: true, height: 120 }, node: { ok: true, network: "dswnm", height: 120 } };
const input = (patch: Omit<Partial<StatusInput>, "miner"> & { miner?: Partial<MinerStatus> } = {}): StatusInput => ({
  hasPayout: true, health: OK, online: true, pausedForHeat: false, tableName: "Hydrology and water", network: "devnet",
  ...patch,
  miner: { ...MINER, ...patch.miner },
});

test("a running miner on a table is mining, in the live tone, with a stop action", () => {
  const s = deriveStatus(input());
  assert.equal(s.kind, "running");
  assert.equal(s.tone, "live");
  assert.equal(s.label, "Mining");
  assert.equal(s.headline, "Mining Hydrology and water");
  assert.deepEqual(s.action, { kind: "stop", label: "Stop mining" });
  assert.equal(s.attention, false);
});

test("a stopped miner is ready the first time and stopped afterwards, never an error", () => {
  const ready = deriveStatus(input({ miner: { running: false, attempts: 0, blocks: 0, shares: 0 } }));
  assert.equal(ready.kind, "ready");
  assert.equal(ready.action?.kind, "start");
  const stopped = deriveStatus(input({ miner: { running: false } }));
  assert.equal(stopped.kind, "stopped");
  assert.equal(stopped.attention, false);
});

test("without a payout address the first thing to do is the wallet", () => {
  const s = deriveStatus(input({ hasPayout: false }));
  assert.equal(s.kind, "no-payout");
  assert.equal(s.attention, true);
  assert.deepEqual(s.action, { kind: "open", label: "Open wallet", screen: "Wallet" });
});

test("a miner error becomes a title and a next step, not the raw message", () => {
  const s = deriveStatus(input({ miner: { running: false, error: "connection refused (os error 111)" } }));
  assert.equal(s.kind, "error");
  assert.equal(s.tone, "danger");
  assert.equal(s.headline, "Could not reach the network");
  assert.doesNotMatch(s.detail, /os error/);
  assert.match(s.detail, /Network settings/);
});

test("a node of another network than the app's is named, before any raw miner error", () => {
  // The day the mainnet replaces the testnet on the same hosts, an installed testnet app finds a mainnet node there.
  const s = deriveStatus(input({ network: "testnet", health: { ...OK, node: { ok: true, network: "swnm", height: 5 } }, miner: { error: "payout address is not a mainnet address" } }));
  assert.equal(s.kind, "wrong-network");
  assert.equal(s.attention, true);
  assert.match(s.headline, /mainnet, not the testnet/);
  assert.match(s.detail, /latest version/);
  assert.deepEqual(s.action, { kind: "open", label: "Open network settings", screen: "Network" });
  // The same network, or a name the app does not know, is no alarm.
  assert.equal(otherNetwork("testnet", "tswnm"), null);
  assert.equal(otherNetwork("testnet", "unknown"), null);
  assert.equal(otherNetwork("mainnet", "tswnm"), "testnet");
});

test("offline, node unreachable and too hot each say what to do", () => {
  const offline = deriveStatus(input({ online: false }));
  assert.equal(offline.kind, "no-network");
  assert.match(offline.detail, /internet connection/);
  const node = deriveStatus(input({ health: { ...OK, node: { ok: false, error: "timed out" } } }));
  assert.equal(node.kind, "node-unreachable");
  assert.deepEqual(node.action, { kind: "open", label: "Open network settings", screen: "Network" });
  const hot = deriveStatus(input({ pausedForHeat: true }));
  assert.equal(hot.kind, "paused-heat");
  assert.equal(hot.label, "Paused");
  assert.match(hot.detail, /5 °C/);
  for (const s of [offline, node, hot]) assert.equal(s.attention, true);
});

test("the first health check not being back yet is not a problem", () => {
  assert.equal(deriveStatus(input({ health: null })).kind, "running");
});

test("connecting, waiting for work and a table without an engine are calm information states", () => {
  assert.equal(deriveStatus(input({ miner: { network: null } })).kind, "connecting");
  assert.equal(deriveStatus(input({ miner: { table: null } })).kind, "waiting");
  const noEngine = deriveStatus(input({ miner: { mining_table: false } }));
  assert.equal(noEngine.kind, "running");
  assert.match(noEngine.detail, /other miners/);
  for (const m of [{ network: null }, { table: null }, { mining_table: false }]) assert.equal(deriveStatus(input({ miner: m })).attention, false);
});

test("errors are explained in plain English and keep the core's text apart", () => {
  const cases: Array<[string, string]> = [
    ["wrong password", "That password did not match"],
    ["the wallet is locked", "The wallet is locked"],
    ["not enough spendable balance for the network fees", "There is not enough spendable balance"],
    ["payout address: bad checksum", "That address does not look right for this network"],
    ["a memo holds at most 128 bytes", "The memo is too long"],
    ["refusing the template: it pays X, not your payout address Y", "The node offered work for another address"],
    ["error sending request for url (https://node.example)", "Could not reach the network"],
    ["set up a wallet or a payout address first", "There is nowhere to send rewards yet"],
  ];
  for (const [raw, title] of cases) {
    const a = explainError(raw);
    assert.equal(a.title, title, raw);
    assert.equal(a.detail, raw);
    assert.match(a.todo, /\.$/);
  }
  const unknown = explainError(new Error("boom 0x7f"));
  assert.equal(unknown.title, "Something went wrong");
  assert.match(unknown.todo, /diagnostics/i);
  assert.equal(explainError(undefined).detail, "");
});

test("losing the mining core is explained as such, with what to do", () => {
  const a = explainError("The app lost contact with its mining core: Failed to fetch");
  assert.equal(a.title, "The app lost contact with its mining core");
  assert.match(a.todo, /Close the app and open it again/);
});
