// What the miner is doing, in one answer, and the plain sentence of every state that needs attention.
import assert from "node:assert/strict";
import { test } from "node:test";

import { explainError } from "../src/advice.ts";
import type { Health, MinerStatus } from "../src/commands.ts";
import { type StatusInput, deriveStatus, localNodeText, otherNetwork, reachText } from "../src/status.ts";

const MINER: MinerStatus = {
  running: true, network: "devnet", payout: "dswnm1x", height: 120, table: [3011, 1], difficulty_bits: 1_441_792, mining_table: true, loading_engine: false,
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
  // The node on this computer only starts with mining: an unreachable remote node is not a problem then.
  const local = deriveStatus(input({ health: { ...OK, node: { ok: false, error: "refused" } }, localSelected: true, miner: { running: false, attempts: 0, blocks: 0 } }));
  assert.equal(local.kind, "ready");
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
    ["a memo holds at most 64 bytes", "The memo is too long"],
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

test("while the local node catches up, the screens say mining waits for it", () => {
  const running = input({ localNode: { state: "syncing", height: 3, best_height: 9, peers: 1 } });
  const s = deriveStatus({ ...running, miner: { ...running.miner, running: true } });
  assert.equal(s.kind, "connecting");
  assert.match(s.detail, /block 3 of 9/);
  assert.equal(s.action?.kind, "stop");
});

test("between two connections the miner stays on: it offers to stop, never to start or to try again", () => {
  const lost: Partial<MinerStatus> = { running: true, network: null, table: null, error: null, attempts: 0, blocks: 0 };
  const connecting = deriveStatus(input({ miner: lost }));
  assert.equal(connecting.kind, "connecting");
  assert.deepEqual(connecting.action, { kind: "stop", label: "Stop mining" });
  assert.match(connecting.detail, /keeps trying by itself/);
  const down = deriveStatus(input({ miner: lost, health: { api: { ok: true, height: 120 }, node: { ok: false, error: "refused" } } as Health }));
  assert.equal(down.kind, "node-unreachable");
  assert.match(down.detail, /resumes by itself/);
});

test("an engine that is still loading is not reported as missing", () => {
  const s = deriveStatus(input({ miner: { mining_table: false, loading_engine: true } }));
  assert.equal(s.kind, "waiting");
  assert.equal(s.attention, false);
  assert.match(s.headline, /Loading the engine/);
  assert.doesNotMatch(s.detail, /no engine/);
});

test("a stopped miner is never promised that it will resume by itself", () => {
  const stopped: Partial<MinerStatus> = { running: false };
  const refused = { api: { ok: true, height: 120 }, node: { ok: false, error: "refused" } } as Health;
  for (const s of [deriveStatus(input({ miner: stopped, health: refused })), deriveStatus(input({ miner: stopped, online: false }))]) {
    assert.doesNotMatch(s.detail, /by itself|try again/i);
    assert.match(s.detail, /Press Start/);
  }
  assert.match(deriveStatus(input({ online: false })).detail, /by itself/);
});

// The app's own node is the default; while it cannot mine, a remote node does. The screens say which one is in use.
const OWN_SYNCING = { state: "syncing", height: 1_000, best_height: 5_000, peers: 3, fallback: true } as const;

test("mining through the remote node while the own node catches up is mining, not waiting", () => {
  const s = deriveStatus(input({ localSelected: true, localNode: OWN_SYNCING }));
  assert.equal(s.kind, "running");
  assert.equal(s.headline, "Mining Hydrology and water");
  assert.match(s.detail, /remote node while the node on this computer catches up \(block 1,000 of 5,000\)/);
  assert.equal(s.attention, false);
});

test("a stopped own node is said when the remote node mines in its place", () => {
  const s = deriveStatus(input({ localSelected: true, localNode: { ...OWN_SYNCING, state: "stopped" } }));
  assert.equal(s.kind, "running");
  assert.match(s.detail, /node on this computer is not running/);
});

test("a remote node that does not answer is said while it is the one in use", () => {
  const down: Health = { api: { ok: true, height: 120 }, node: { ok: false, error: "refused" } };
  const s = deriveStatus(input({ health: down, localSelected: true, localNode: OWN_SYNCING, miner: { network: null } }));
  assert.equal(s.kind, "node-unreachable");
});

test("the sentence about the own node does not say that mining waits when the remote node mines", () => {
  assert.equal(localNodeText(OWN_SYNCING), "The local node is syncing: block 1,000 of 5,000. Mining goes through the remote node meanwhile.");
  assert.equal(localNodeText({ ...OWN_SYNCING, fallback: false }), "The local node is syncing: block 1,000 of 5,000. Mining waits.");
});

test("a node is called reachable only once a node from outside has connected", () => {
  assert.equal(reachText(undefined, 18600), null);
  assert.equal(reachText("", 18600), null);
  assert.match(reachText("opened", 18600)!, /not proven reachable/);
  assert.match(reachText("confirmed", 18600)!, /^Reachable/);
  for (const word of ["searching", "no_router", "shared_address", "closed"]) assert.match(reachText(word, 18600)!, /^Not reachable/);
});
