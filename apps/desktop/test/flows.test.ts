// The send flow, onboarding steps, network settings checks and the diagnostics report.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { endpointProblem, addressProblem, usesPreset, withNetwork, networkClosed, addressPrefix, PRESETS } from "../src/network-view.ts";
import { diagnosticsReport, countByLevel, filterLines, levelOf, REPORT_LINES } from "../src/diagnostics.ts";
import { ONBOARDING_STEPS, firstStep, modeConfig, modeOf, modeReady, nextStep, previousStep, skipsWalletStep, stepIndex, walletPanel } from "../src/onboarding-steps.ts";
import { MEMO_MAX_BYTES, checkDraft, reviewRows, stepNumber } from "../src/send-flow.ts";
import type { Config } from "../src/commands.ts";

test("the send flow has three steps: details, review, sent", () => {
  assert.deepEqual([stepNumber("details"), stepNumber("review"), stepNumber("sent")], [1, 2, 3]);
});

test("the details step checks the amount against the spendable balance and the memo size", () => {
  const ok = checkDraft({ to: "dswnm1abc", amountText: "1.5", memo: "" }, 500_000_000);
  assert.equal(ok.amount, 150_000_000n);
  assert.equal(ok.ready, true);
  assert.equal(checkDraft({ to: "", amountText: "1", memo: "" }, 500_000_000).ready, false);
  assert.equal(checkDraft({ to: "dswnm1abc", amountText: "", memo: "" }, 1).ready, false);
  assert.match(checkDraft({ to: "x", amountText: "abc", memo: "" }, 1).errors.amount!, /at most 8 decimals/);
  assert.match(checkDraft({ to: "x", amountText: "0", memo: "" }, 1).errors.amount!, /positive amount/);
  assert.match(checkDraft({ to: "x", amountText: "6", memo: "" }, 500_000_000).errors.amount!, /more than your spendable balance/);
  assert.equal(checkDraft({ to: "x", amountText: "6", memo: "" }, null).errors.amount, undefined, "balance unknown: the node decides");
  assert.match(checkDraft({ to: "x", amountText: "1", memo: "é".repeat(MEMO_MAX_BYTES / 2 + 1) }, null).errors.memo!, /64 bytes/);
  assert.match(checkDraft({ to: "dswnm1 abc", amountText: "1", memo: "" }, null).errors.to!, /no spaces/);
});

test("the review lists what leaves, the fee and the total from the core's quote, and the memo only when there is one", () => {
  const quote = { amount: "150000000", fee: "54390", total: "150054390", bytes: 5439 };
  const rows = reviewRows({ from: "dswnm1from", kind: "hybrid", to: " dswnm1to ", quote, memo: "" });
  assert.deepEqual(rows.map((r) => r.label), ["From", "To", "Amount", "Network fee", "Total", "Signature"]);
  assert.equal(rows[1]!.value, "dswnm1to");
  assert.equal(rows[2]!.value, "1.5 SWNM");
  assert.equal(rows[3]!.value, "0.0005439 SWNM");
  assert.equal(rows[4]!.value, "1.5005439 SWNM");
  assert.equal(rows[4]!.strong, true);
  assert.match(rows[5]!.value, /Hybrid: Ed25519 and ML-DSA-65/);
  const classical = reviewRows({ from: "a", kind: "classical", to: "b", quote, memo: "rent" });
  assert.match(classical.find((r) => r.label === "Signature")!.value, /not quantum-resistant/);
  assert.equal(classical.at(-1)!.value, "rent");
});

test("onboarding runs welcome, benchmark, wallet, pool or solo, summary", () => {
  assert.deepEqual(ONBOARDING_STEPS.map((s) => s.id), ["welcome", "benchmark", "wallet", "mode", "summary"]);
  assert.equal(nextStep("welcome"), "benchmark");
  assert.equal(nextStep("summary"), "summary");
  assert.equal(previousStep("welcome"), "welcome");
  assert.equal(previousStep("mode"), "wallet");
  assert.equal(stepIndex("summary"), 4);
  assert.equal(firstStep(false), "welcome");
  assert.equal(firstStep(true), "benchmark");
});

test("pool or solo: a pool address means pool, and each mode says when it can be confirmed", () => {
  assert.equal(modeOf(null), "solo");
  assert.equal(modeOf(""), "solo");
  assert.equal(modeOf("dswnm1pool"), "pool");
  assert.equal(modeReady("solo", { hasPayout: true, poolAddress: "", poolNode: "" }), true);
  assert.equal(modeReady("solo", { hasPayout: false, poolAddress: "", poolNode: "" }), false);
  assert.equal(modeReady("pool", { hasPayout: true, poolAddress: "dswnm1pool", poolNode: "" }), false);
  assert.equal(modeReady("pool", { hasPayout: true, poolAddress: "dswnm1pool", poolNode: "http://pool:28556" }), true);
});

const CONFIG: Config = { network: "devnet", node: PRESETS.devnet.node, api: PRESETS.devnet.api, wallet_address: null, classical_address: null, payout_address: null, pool: null, local_node: false, mine_at_sign_in: false, help_network: false, help_manual: false, help_port: 18600, help_max_peers: 16, help_upload_mb: 200, power: "balanced", theme: "ink", onboarded: true, benchmark: null };

test("endpoints and addresses are checked in plain words", () => {
  assert.equal(endpointProblem("https://node.example.org:28546", "node address"), null);
  assert.equal(endpointProblem("http://127.0.0.1:28546", "node address"), null);
  assert.match(endpointProblem("", "node address")!, /Enter the node address/);
  assert.match(endpointProblem("node.example.org", "node address")!, /not a valid address/);
  assert.match(endpointProblem("ftp://node.example.org", "node address")!, /starts with http/);
  assert.equal(addressProblem("", "devnet"), null);
  assert.match(addressProblem("tswnm1abc", "devnet")!, /starts with dswnm1/);
  assert.match(addressProblem("tswnm1 abc", "testnet")!, /no spaces/);
  assert.equal(addressProblem("tswnm1abc", "testnet"), null);
});

test("switching network brings the endpoints of that network and keeps the rest", () => {
  const t = withNetwork(CONFIG, "testnet");
  assert.equal(t.node, PRESETS.testnet.node);
  assert.equal(t.power, "balanced");
  assert.equal(usesPreset(t), true);
  assert.equal(usesPreset({ ...t, node: "https://mine.example.org" }), false);
});

test("the mainnet is offered, refused while closed, and brings its own endpoints once open", () => {
  const closed = { open: false, missing: ["the node address", "the package address"], node: null, api: null };
  const open = { open: true, missing: [], node: "https://node.example.org", api: "https://api.example.org" };
  assert.match(networkClosed("mainnet", closed)!, /not open in this version.*node address, the package address/);
  assert.match(networkClosed("mainnet", null)!, /not open/);
  assert.equal(networkClosed("mainnet", open), null);
  assert.equal(networkClosed("testnet", closed), null);
  assert.equal(networkClosed("devnet", closed), null);
  assert.equal(withNetwork(CONFIG, "mainnet", closed).node, "", "no endpoint is invented while the mainnet is closed");
  const m = withNetwork(CONFIG, "mainnet", open);
  assert.deepEqual([m.network, m.node, m.api], ["mainnet", "https://node.example.org", "https://api.example.org"]);
  assert.equal(usesPreset(m, open), true);
  assert.equal(addressPrefix("mainnet"), "swnm1");
  assert.equal(addressProblem("tswnm1abc", "mainnet")?.includes("starts with swnm1"), true);
  assert.equal(addressProblem("swnm1abc", "mainnet"), null);
});

test("log lines are classified, filtered and counted", () => {
  const lines = ["miner started (Balanced, 8 threads)", "miner lost its node: timed out; reconnecting in 2 s", "miner stopped: refusing the template", "exported /x/y.csv"];
  assert.deepEqual(lines.map(levelOf), ["info", "warn", "error", "info"]);
  assert.deepEqual(filterLines(lines, "all", ""), lines);
  assert.deepEqual(filterLines(lines, "warn", ""), [lines[1], lines[2]]);
  assert.deepEqual(filterLines(lines, "error", ""), [lines[2]]);
  assert.deepEqual(filterLines(lines, "all", " EXPORTED "), [lines[3]]);
  assert.deepEqual(countByLevel(lines), { error: 1, warn: 1, info: 2 });
});

test("the diagnostics report is complete, short about addresses and holds no secret", () => {
  const logs = Array.from({ length: 300 }, (_, i) => `line ${i}`);
  const text = diagnosticsReport({
    version: "0.1.0", network: "testnet", node: "https://node.example", api: "https://api.example", mode: "pool",
    walletAddress: "tswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qazj3rd", cores: 16, power: "balanced", cpuName: "Test CPU", gpuNames: [],
    health: { node: "connected, height 10", api: "unreachable" }, online: true, engine: "Processor: No GPU engine for this table, the processor mines it",
    miner: { running: true, height: 10, rate: 48_200, shares: 5, sharesAccepted: 4, blocks: 0, error: null }, logs, generated: "2026-12-12 10:00 UTC",
  });
  assert.match(text, /^Swanomaly Miner 0\.1\.0\nGenerated 2026-12-12 10:00 UTC/);
  assert.match(text, /Network: testnet \(pool mining\)/);
  assert.match(text, /Wallet address: tswnm1qr…3qazj3rd/, "short form only");
  assert.doesNotMatch(text, /tswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qazj3rd/);
  assert.match(text, /Graphics: none found/);
  assert.match(text, /Shares: 4 accepted of 5 sent/);
  assert.match(text, /Engine: Processor: No GPU engine/);
  assert.match(text, new RegExp(`last ${REPORT_LINES} lines`));
  assert.ok(text.includes("line 299") && !text.includes("line 100\n"), "only the newest lines");
  assert.doesNotMatch(text, /password|phrase|secret/i);
});

test("a stored phrase without an address is unlocked, and a stored phrase is never replaced", () => {
  const lost = { exists: true, address: null, payout_only: null }; // settings lost, keychain kept
  assert.equal(skipsWalletStep(lost), false);
  assert.equal(walletPanel(lost), "unlock");
  assert.equal(walletPanel({ exists: true, address: "swnm1x" }), "stored");
  assert.equal(walletPanel({ exists: true, address: null, payout_only: "swnm1p" }), "unlock");
  assert.equal(skipsWalletStep({ exists: true, address: null, payout_only: "swnm1p" }), true);
  assert.equal(skipsWalletStep({ exists: true, address: "swnm1x" }), true);
  assert.equal(skipsWalletStep({ exists: false, payout_only: "swnm1p" }), true);
  assert.equal(skipsWalletStep({ exists: false }), false);
  assert.equal(skipsWalletStep({ exists: false, address: "swnm1x" }), false); // keychain entry gone: offer a wallet again
  assert.equal(walletPanel({ exists: false }), "choose");
});

test("the onboarding screen offers Create only when no phrase is stored", () => {
  const screen = readFileSync(new URL("../src/Onboarding.tsx", import.meta.url), "utf8");
  const create = screen.indexOf("commands.newPhrase()");
  assert.ok(create > 0 && screen.lastIndexOf('panel === "choose" ? (', create) > screen.lastIndexOf("function WalletStep", create));
  assert.equal(screen.indexOf("commands.newPhrase()", create + 1), -1, "a second way to create a wallet must be guarded too");
});

// The app mines on its own node by default; a pool gives the work itself, so choosing one must turn the own node off.
test("choosing a pool turns the node on this computer off, solo keeps the choice", () => {
  const config = { network: "mainnet", node: "https://node.example.invalid", pool: null, local_node: true } as Config;
  const pooled = modeConfig(config, "pool", { address: " swnm1pool ", node: " https://pool.example.invalid " });
  assert.deepEqual([pooled.pool, pooled.node, pooled.local_node], ["swnm1pool", "https://pool.example.invalid", false]);
  const solo = modeConfig(config, "solo", { address: "", node: "" });
  assert.deepEqual([solo.pool, solo.node, solo.local_node], [null, "https://node.example.invalid", true]);
});
