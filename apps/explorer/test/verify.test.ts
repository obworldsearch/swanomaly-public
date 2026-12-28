// The browser checks and the terminal. The comparison with real chain data (node RPC on a devnet)
// is a separate test; here the cross-language vector and the behaviour on bad data.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { attemptRate, formatRate, windowStats } from "../lib/stats.ts";
import { amount, type Line, type ReadClient, run } from "../lib/terminal.ts";
import { fromHex, hashTarget, merkleRoot, type ProofInput, taggedHash, toHex, verifyBlock } from "../lib/verify.ts";

test("the tagged hash matches the Rust vector of swanomaly-primitives", () => {
  // hash.rs, SEAL_SEED_0X11.
  assert.equal(
    toHex(taggedHash("swanomaly/v1/seal", new Uint8Array(32).fill(0x11))),
    "81af40b24bbb0350e42c20ffd690f9d0847a2c4c64bd2a51a9b8f4900000cb2c",
  );
});

test("the target halves with every hash bit", () => {
  assert.equal(hashTarget(0n), (1n << 256n) - 1n);
  assert.equal(hashTarget(65_536n), 1n << 255n);
  assert.equal(hashTarget(8n * 65_536n), 1n << 248n);
  assert.equal(hashTarget(257n * 65_536n), 0n);
});

test("the empty Merkle root is zero and an odd leaf is promoted", () => {
  assert.equal(toHex(merkleRoot([])), "0".repeat(64));
  const [a, b, c] = [1, 2, 3].map((n) => Uint8Array.of(n)) as [Uint8Array, Uint8Array, Uint8Array];
  const leaf = (x: Uint8Array) => taggedHash("swanomaly/v1/merkle", Uint8Array.of(0), x);
  const node = (x: Uint8Array, y: Uint8Array) => taggedHash("swanomaly/v1/merkle", Uint8Array.of(1), x, y);
  assert.equal(toHex(merkleRoot([a, b, c])), toHex(node(node(leaf(a), leaf(b)), leaf(c))));
});

test("amounts are exact and the hashrate is the work over the time", () => {
  assert.equal(formatRate(389_309), "389.31 kH/s");
  assert.equal(formatRate(1_700_450), "1.7 MH/s");
  assert.equal(formatRate(12), "12 H/s");
  assert.equal(formatRate(null), "not enough blocks");
  assert.equal(amount(19_800_000 * 100_000_000), "19,800,000 SWNM");
  assert.equal(amount(1), "0.00000001 SWNM");
  assert.equal(attemptRate([{ height: 1, timestamp: 0, difficulty_bits: "10" }]), null);
  assert.equal(
    attemptRate([
      // The genesis block, long before the first mined one, changes nothing.
      { height: 0, timestamp: -1_000_000, difficulty_bits: "10" },
      { height: 1, timestamp: 0, difficulty_bits: "10" },
      { height: 2, timestamp: 100, difficulty_bits: "10" },
      { height: 3, timestamp: 200, difficulty_bits: "10" },
    ]),
    (2 * 1024) / 200,
  );
  assert.equal(
    windowStats([
      { height: 0, timestamp: -1_000_000, share_count: 0 },
      { height: 1, timestamp: 0, share_count: 0 },
      { height: 2, timestamp: 90, share_count: 0 },
    ]).meanBlockSeconds,
    90,
  );
  assert.deepEqual(
    windowStats([
      { height: 2, timestamp: 240, share_count: 3 },
      { height: 1, timestamp: 120, share_count: 1 },
    ]),
    { blocks: 2, shares: 4, sharesPerBlock: 2, meanBlockSeconds: 120 },
  );
});

// A two-block chain built here. Difficulty equal to rarity leaves no hash bit, so every ticket meets
// the target. The rewards follow ADR 0140: Development Fund 10%, miners 90% (winner 30%, share pool 70%).
const rewards = {
  subsidy: 1_000_000_000,
  fees: 0,
  winner: 270_000_000,
  round_pool: 630_000_000,
  founder_operations: 80_000_000,
  founder_vesting: 20_000_000,
  fee_burn: 0,
};

function block(height: number, parent: string): { proof: ProofInput; hash: string } {
  const header = new Uint8Array(265);
  const view = new DataView(header.buffer);
  view.setUint32(4, 3, true); // chain id
  view.setBigUint64(8, BigInt(height), true);
  header.set(fromHex(parent), 16);
  if (height > 0) {
    header.fill(0x07, 201, 233); // trace digest
    header.fill(0x5a, 233, 265); // nonce
  }
  const hash = toHex(taggedHash("swanomaly/v1/block", header));
  return {
    hash,
    proof: {
      height,
      hash,
      header: toHex(header),
      share_leaves: [],
      trace_digest: height === 0 ? null : "07".repeat(32),
      nonce: height === 0 ? null : "5a".repeat(32),
      rewards: height === 0 ? { ...rewards, subsidy: 0, winner: 0, round_pool: 0, founder_operations: 0, founder_vesting: 0 } : rewards,
    },
  };
}

const genesis = block(0, "00".repeat(32));
const first = block(1, genesis.hash);
const status = (proof: ProofInput, name: string, parent: string | null = genesis.hash) =>
  verifyBlock(proof, parent).checks.find((c) => c.name === name)?.status;

test("a consistent block passes and every altered one fails", () => {
  assert.deepEqual(
    verifyBlock(first.proof, genesis.hash).checks.map((c) => [c.name, c.status]),
    [
      ["header", "ok"],
      ["parent", "ok"],
      ["proof of work", "ok"],
      ["share root", "ok"],
      ["paid shares", "ok"],
      ["share target", "ok"],
      ["reward split", "ok"],
    ],
  );
  assert.equal(status({ ...first.proof, hash: genesis.hash }, "header"), "fail");
  assert.equal(status({ ...first.proof, nonce: "00".repeat(32) }, "header"), "fail", "the served nonce is the header's");
  assert.equal(status({ ...first.proof, trace_digest: "00".repeat(32) }, "header"), "fail", "the served trace digest is the header's");
  assert.equal(status(first.proof, "parent", first.hash), "fail");
  assert.equal(status({ ...first.proof, share_leaves: ["00".repeat(297)] }, "share root"), "fail");
  assert.equal(status({ ...first.proof, share_leaves: ["00".repeat(149)] }, "paid shares"), "fail");
  assert.equal(verifyBlock(genesis.proof, null).checks.find((c) => c.name === "proof of work")?.status, "skipped");
});

test("the reward split follows ADR 0140 and a wrong split fails", () => {
  const split = (r: Partial<ProofInput["rewards"]>) => status({ ...first.proof, rewards: { ...rewards, ...r } }, "reward split");
  assert.equal(split({}), "ok");
  // A 2% pool taken from the miners would leave them 88%.
  assert.equal(split({ winner: 264_000_000, round_pool: 616_000_000, founder_operations: 100_000_000 }), "fail");
  assert.equal(split({ winner: 280_000_000, round_pool: 620_000_000 }), "fail");
  assert.equal(split({ founder_operations: 90_000_000 }), "fail");
  // Fees: half burned, the other half to the winner (the odd cygnet is a rounding remainder).
  assert.equal(split({ fees: 101, winner: 270_000_050, fee_burn: 50 }), "ok");
  assert.equal(split({ fees: 101, winner: 270_000_051, fee_burn: 50 }), "fail");
});

function client(proofs: ProofInput[], refusals = 0): ReadClient {
  let refused = 0;
  return {
    status: async () => ({ height: 1, hash: first.hash }),
    proofs: async (from: number, limit = 1) => {
      if (refused++ < refusals) throw Object.assign(new Error("slow down"), { status: 429 });
      return proofs.filter((p) => p.height >= from && p.height < from + limit) as never;
    },
    blocks: async () => [],
    block: async () => {
      throw Object.assign(new Error("not found"), { status: 404 });
    },
    network: async () => ({}) as never,
    supply: async () => ({}) as never,
  };
}

async function output(command: string, c: ReadClient): Promise<string> {
  const lines: Line[] = [];
  await run(command, { client: c, print: (l) => lines.push(l), wait: async () => {} });
  return lines.map((l) => l.text).join("\n");
}

test("verify all covers every height, waits out the rate limit and refuses a hole", async () => {
  const chain = [genesis.proof, first.proof];
  assert.match(await output("verify all", client(chain, 3)), /no check failed over 2 blocks/);
  assert.match(await output("verify all", client([first.proof])), /error: the server sent no block at height 0/);
  assert.match(await output("verify 1", client(chain)), /reward split\s+pass/);
});

test("unknown commands and bad arguments say so", async () => {
  const c = client([]);
  assert.match(await output("send 5", c), /unknown command/);
  assert.match(await output("gbh abc", c), /usage: getblockhash/);
  assert.match(await output("gbh 9", c), /^not found$/);
  assert.match(await output("blocks 0", c), /usage: blocks/);
  assert.match(await output("help", c), /verify all/);
});

// Built by the chain's own Rust code (crates/public-api/src/proof.rs), with three paid shares.
const rust = JSON.parse(readFileSync(new URL("fixtures/share-proof.json", import.meta.url), "utf8")) as { proof: ProofInput };

// The Rust fixture's three shares carry stand-in digests (it checks the view and the hashing, not a
// table simulator), so their tickets are self-consistent but not under the share target: the one
// check that must say so.
test("a block built by the Rust code passes, paid shares included; stand-in tickets miss the share target", () => {
  assert.deepEqual(
    verifyBlock(rust.proof, null).checks.map((c) => [c.name, c.status]),
    [
      ["header", "ok"],
      ["parent", "skipped"],
      ["proof of work", "ok"],
      ["share root", "ok"],
      ["paid shares", "ok"],
      ["share target", "fail"],
      ["reward split", "ok"],
    ],
  );
});

test("altering the Rust block's shares, nonce or rewards fails", () => {
  const of = (proof: ProofInput, name: string) => verifyBlock(proof, null).checks.find((c) => c.name === name)?.status;
  const [first, second, third] = rust.proof.share_leaves as [string, string, string];
  assert.equal(of({ ...rust.proof, share_leaves: [second, first, third] }, "share root"), "fail");
  assert.equal(of({ ...rust.proof, share_leaves: [first, second] }, "share root"), "fail");
  // A share whose ticket was not derived from its own trace digest.
  const forged = first.slice(0, -2) + (first.endsWith("00") ? "01" : "00");
  assert.equal(of({ ...rust.proof, share_leaves: [forged, second, third] }, "paid shares"), "fail");
  // A share of the block below (its height, at byte 8 of its template): a block lists only shares of its own round.
  const older = first.slice(0, 16) + "06" + first.slice(18);
  assert.match(verifyBlock({ ...rust.proof, share_leaves: [older, second, third] }, null).checks.find((c) => c.name === "paid shares")?.detail ?? "", /another round/);
  assert.equal(of({ ...rust.proof, nonce: "00".repeat(32) }, "header"), "fail");
  assert.equal(of({ ...rust.proof, rewards: { ...rust.proof.rewards, winner: rust.proof.rewards.winner + 1 } }, "reward split"), "fail");
});

test("the share target is 6 hash bits easier than the block at rarity 0, 2 bits otherwise", () => {
  const share = (difficulty: bigint, rarity: bigint, ticketBit: number) => {
    const leaf = new Uint8Array(297);
    const view = new DataView(leaf.buffer);
    view.setBigInt64(64, difficulty * 65_536n, true);
    view.setBigInt64(72, rarity * 65_536n, true);
    leaf[265 + 31 - (ticketBit >> 3)] = 1 << (ticketBit % 8);
    return status({ ...first.proof, share_leaves: [toHex(leaf)] }, "share target");
  };
  assert.equal(share(20n, 0n, 240), "ok"); // under 2^242 (6 bits), over 2^238 (2 bits)
  assert.equal(share(20n, 0n, 243), "fail");
  assert.equal(share(21n, 1n, 240), "fail"); // with a rarity, still 2 bits only
  assert.equal(share(21n, 1n, 237), "ok");
});
