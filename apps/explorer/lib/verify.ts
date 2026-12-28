// Re-checks a block from its bytes (ADR 0106 §3, ADR 0139), with no trust in what the explorer
// renders: header hash, link to the parent, the ticket of the winning attempt against its target,
// every paid share (self-contained: template, nonce, trace digest, ticket), the paid-share root and
// the reward split (ADR 0140). Results are public and a full node replays the winning attempt
// itself; this code cannot run a table's simulator, so that one step stays with the nodes and with
// anyone who replays (template, nonce) with the table's reference simulator. Pure functions, run in
// the browser.
import { blake3 } from "@noble/hashes/blake3.js";
import { BPS_DENOMINATOR, DEV_FUND_BPS, FEE_BURN_BPS, MINER_BPS, ROUND_POOL_BPS_OF_M, WINNER_BPS_OF_M } from "@swanomaly/ui";

const utf8 = new TextEncoder();
/** The template is the first 15 header fields; the header adds the trace digest and the nonce. */
const TEMPLATE_BYTES = 201;
const HEADER_BYTES = TEMPLATE_BYTES + 64;
/** A paid share: template, nonce, trace digest, ticket. */
const SHARE_LEAF_BYTES = TEMPLATE_BYTES + 96;
/** A share is 2 hash bits easier than a block (params.rs SHARE_HASH_OFFSET), in bit units. */
const SHARE_HASH_OFFSET = 2n * 65_536n;
/** Open lottery (rarity 0): no rarity to relax, so 4 more hash bits (params.rs SHARE_RARITY_OFFSET). */
const SHARE_RARITY_OFFSET = 4n * 65_536n;

export function fromHex(hex: string): Uint8Array {
  if (hex.length % 2 !== 0 || /[^0-9a-f]/i.test(hex)) throw new Error("not hexadecimal");
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = Number.parseInt(hex.slice(2 * i, 2 * i + 2), 16);
  return out;
}

export const toHex = (bytes: Uint8Array) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

function concat(...parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/** The protocol's tagged hash: BLAKE3 in key-derivation mode with the tag as context. */
export function taggedHash(tag: string, ...parts: Uint8Array[]): Uint8Array {
  return blake3(concat(...parts), { context: utf8.encode(tag) });
}

const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);

export interface Template {
  version: number;
  chainId: number;
  height: bigint;
  prevHash: Uint8Array;
  timestamp: bigint;
  tableId: number;
  tableVersion: number;
  difficultyBits: bigint;
  rarityBits: bigint;
  flags: number;
  txRoot: Uint8Array;
  shareRoot: Uint8Array;
  stateRoot: Uint8Array;
  miner: Uint8Array;
}

export interface Header extends Template {
  /** Trace digest of the winning attempt (replaying template and nonce gives it again). */
  traceDigest: Uint8Array;
  /** Nonce of the winning attempt, in the clear. */
  nonce: Uint8Array;
}

/** Reads the first 15 header fields (B.3): little-endian, fixed order. Returns the template and where it ends. */
function readTemplate(bytes: Uint8Array): Template {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const take = (n: number) => bytes.slice(at, (at += n));
  const u32 = () => view.getUint32((at += 4) - 4, true);
  const u64 = () => view.getBigUint64((at += 8) - 8, true);
  const i64 = () => view.getBigInt64((at += 8) - 8, true);
  return {
    version: u32(),
    chainId: u32(),
    height: u64(),
    prevHash: take(32),
    timestamp: u64(),
    tableId: u32(),
    tableVersion: u32(),
    difficultyBits: i64(),
    rarityBits: i64(),
    flags: u32(),
    txRoot: take(32),
    shareRoot: take(32),
    stateRoot: take(32),
    miner: take(21),
  };
}

/** Reads the Borsh header: the template, then the trace digest and the nonce. */
export function decodeHeader(bytes: Uint8Array): Header {
  if (bytes.length !== HEADER_BYTES) throw new Error(`a header has ${HEADER_BYTES} bytes, got ${bytes.length}`);
  return { ...readTemplate(bytes), traceDigest: bytes.slice(TEMPLATE_BYTES, TEMPLATE_BYTES + 32), nonce: bytes.slice(TEMPLATE_BYTES + 32) };
}

const BIT_UNIT = 65_536n;
const MAX_TARGET = (1n << 256n) - 1n;

/** T_hash(H), H in bit units (Appendix A.2): the cubic approximation of aserti3-2d. */
export function hashTarget(hashBits: bigint): bigint {
  if (hashBits <= 0n) return MAX_TARGET;
  const e = 256n * BIT_UNIT - hashBits;
  if (e < 0n) return 0n;
  const shift = e >> 16n;
  const f = e & 0xffffn;
  const factor = 65_536n + ((195_766_423_245_049n * f + 971_821_376n * f * f + 5_127n * f * f * f + (1n << 47n)) >> 48n);
  const target = (factor << shift) >> 16n;
  return target > MAX_TARGET ? MAX_TARGET : target;
}

const asNumber = (bytes: Uint8Array) => BigInt("0x" + (toHex(bytes) || "0"));

/** Binary BLAKE3 Merkle root (B.1): an odd node is promoted, the empty root is zero. */
export function merkleRoot(leaves: Uint8Array[]): Uint8Array {
  const tag = "swanomaly/v1/merkle";
  let level = leaves.map((leaf) => taggedHash(tag, Uint8Array.of(0), leaf));
  if (level.length === 0) return new Uint8Array(32);
  while (level.length > 1) {
    const next: Uint8Array[] = [];
    for (let i = 0; i < level.length; i += 2) {
      const right = level[i + 1];
      next.push(right ? taggedHash(tag, Uint8Array.of(1), level[i]!, right) : level[i]!);
    }
    level = next;
  }
  return level[0]!;
}

/** What `/v1/proofs` serves for one block (the fields the checks read). */
export interface ProofInput {
  height: number;
  hash: string;
  header: string;
  share_leaves: string[];
  /** Trace digest of the winning attempt, hex; absent for the genesis block. */
  trace_digest?: string | null;
  /** Nonce of the winning attempt, hex; absent for the genesis block. */
  nonce?: string | null;
  rewards: {
    subsidy: number;
    fees: number;
    winner: number;
    round_pool: number;
    founder_operations: number;
    founder_vesting: number;
    fee_burn: number;
  };
}

export type CheckName = "header" | "parent" | "proof of work" | "share root" | "paid shares" | "share target" | "reward split";

export interface Check {
  name: CheckName;
  /** `skipped` is not a pass: the check did not run. */
  status: "ok" | "fail" | "skipped";
  detail: string;
}

export interface Verdict {
  height: number;
  /** The hash recomputed from the header bytes. */
  hash: string;
  checks: Check[];
}

/** The ticket of an attempt: H(trace digest, template hash). */
const ticketOf = (traceDigest: Uint8Array, templateBytes: Uint8Array) =>
  taggedHash("swanomaly/v1/ticket", traceDigest, taggedHash("swanomaly/v1/template", templateBytes));

/** One paid share is self-contained: its ticket follows from its own template and trace digest, and its payout address is the template's miner.
 * A block lists shares of its own round only (same height and parent, ADR 0177). */
function checkShares(leaves: Uint8Array[], header: Header): Check {
  const name = "paid shares";
  for (const [i, leaf] of leaves.entries()) {
    const template = leaf.slice(0, TEMPLATE_BYTES);
    const trace = leaf.slice(TEMPLATE_BYTES + 32, TEMPLATE_BYTES + 64);
    const ticket = leaf.slice(TEMPLATE_BYTES + 64);
    const fields = readTemplate(template);
    if (fields.chainId !== header.chainId || fields.height !== header.height || !same(fields.prevHash, header.prevHash))
      return { name, status: "fail", detail: `share ${i + 1} belongs to another round` };
    if (!same(ticketOf(trace, template), ticket))
      return { name, status: "fail", detail: `share ${i + 1}: the ticket does not follow from its trace digest and template` };
  }
  return {
    name,
    status: "ok",
    detail: leaves.length === 0 ? "this block pays no share round" : `${leaves.length} shares: round, miner and ticket follow from each share's own bytes`,
  };
}

/** The public half of the share condition: ticket < T_hash(L - b - 2 bits), 4 bits easier again when b is 0, with L and b
 * of the share's own template (difficulty.rs share_target). */
function checkShareTarget(leaves: Uint8Array[]): Check {
  const name = "share target";
  for (const [i, leaf] of leaves.entries()) {
    const fields = readTemplate(leaf.slice(0, TEMPLATE_BYTES));
    const offset = fields.rarityBits === 0n ? SHARE_HASH_OFFSET + SHARE_RARITY_OFFSET : SHARE_HASH_OFFSET;
    if (asNumber(leaf.slice(TEMPLATE_BYTES + 64)) >= hashTarget(fields.difficultyBits - fields.rarityBits - offset))
      return { name, status: "fail", detail: `share ${i + 1}: the ticket is over the share target` };
  }
  return { name, status: "ok", detail: leaves.length === 0 ? "this block pays no share round" : `${leaves.length} tickets under the share target` };
}

const bps = (amount: bigint, rate: number) => (amount * BigInt(rate)) / BigInt(BPS_DENOMINATOR);

/** The split of ADR 0140: Development Fund 10% of the subsidy, miners 90% (winner 30%, share pool 70%), half of the fees burned (the odd cygnet of the fees goes to the Development Fund). */
function checkRewards(r: ProofInput["rewards"]): Check {
  const name = "reward split";
  const subsidy = BigInt(r.subsidy);
  const fees = BigInt(r.fees);
  const developmentFund = bps(subsidy, DEV_FUND_BPS);
  const miners = subsidy - developmentFund;
  const burn = bps(fees, FEE_BURN_BPS);
  const expected = {
    winner: bps(miners, WINNER_BPS_OF_M) + bps(fees, BPS_DENOMINATOR - FEE_BURN_BPS),
    pool: bps(miners, ROUND_POOL_BPS_OF_M),
    fund: developmentFund,
    burn,
  };
  const got = {
    winner: BigInt(r.winner),
    pool: BigInt(r.round_pool),
    fund: BigInt(r.founder_operations) + BigInt(r.founder_vesting),
    burn: BigInt(r.fee_burn),
  };
  const wrong = (Object.keys(expected) as (keyof typeof expected)[]).find((k) => expected[k] !== got[k]);
  if (wrong) return { name, status: "fail", detail: `${wrong} is ${got[wrong]} cygnets, the rule gives ${expected[wrong]}` };
  return {
    name,
    status: "ok",
    detail: `miners ${MINER_BPS / 100}% (winner ${WINNER_BPS_OF_M / 100}%, share pool ${ROUND_POOL_BPS_OF_M / 100}%), Development Fund ${DEV_FUND_BPS / 100}%`,
  };
}

/**
 * Re-checks one block. `previousHash` is the hash this code recomputed for the block below, when
 * the caller has it.
 */
export function verifyBlock(proof: ProofInput, previousHash: string | null): Verdict {
  const checks: Check[] = [];
  let header: Header;
  let bytes: Uint8Array;
  try {
    bytes = fromHex(proof.header);
    header = decodeHeader(bytes);
  } catch (e) {
    return { height: proof.height, hash: "", checks: [{ name: "header", status: "fail", detail: String(e) }] };
  }
  const hash = taggedHash("swanomaly/v1/block", bytes);
  // The attempt is served twice, as fields and inside the header: both must agree.
  const attemptOk =
    header.height === 0n || (proof.trace_digest === toHex(header.traceDigest) && proof.nonce === toHex(header.nonce));
  const hashOk = toHex(hash) === proof.hash && header.height === BigInt(proof.height) && attemptOk;
  checks.push({
    name: "header",
    status: hashOk ? "ok" : "fail",
    detail: hashOk
      ? "hash, height, trace digest and nonce match the header bytes"
      : "the served hash, height, trace digest or nonce does not match the header",
  });
  if (previousHash === null) {
    checks.push({ name: "parent", status: "skipped", detail: "the block below was not re-computed" });
  } else {
    const linked = toHex(header.prevHash) === previousHash;
    checks.push({
      name: "parent",
      status: linked ? "ok" : "fail",
      detail: linked ? "links to the re-computed block below" : "does not link to the block below",
    });
  }

  if (header.height === 0n) {
    checks.push({ name: "proof of work", status: "skipped", detail: "the genesis block is not mined" });
  } else {
    const ticket = ticketOf(header.traceDigest, bytes.slice(0, TEMPLATE_BYTES));
    const met = asNumber(ticket) < hashTarget(header.difficultyBits - header.rarityBits);
    checks.push({
      name: "proof of work",
      status: met ? "ok" : "fail",
      detail: met ? `ticket ${toHex(ticket).slice(0, 16)}… is under the target` : "the ticket is over the target",
    });
  }

  try {
    const leaves = proof.share_leaves.map(fromHex);
    const sized = leaves.every((l) => l.length === SHARE_LEAF_BYTES);
    const rooted = sized && same(merkleRoot(leaves), header.shareRoot);
    checks.push({
      name: "share root",
      status: rooted ? "ok" : "fail",
      detail: rooted ? `${leaves.length} paid shares give the header's root` : "the paid shares do not give the header's root",
    });
    if (sized) {
      checks.push(checkShares(leaves, header), checkShareTarget(leaves));
    } else {
      checks.push({ name: "paid shares", status: "fail", detail: "a share has the wrong size" });
      checks.push({ name: "share target", status: "skipped", detail: "the shares could not be read" });
    }
  } catch (e) {
    checks.push({ name: "share root", status: "fail", detail: String(e) });
    checks.push({ name: "paid shares", status: "fail", detail: "the shares could not be read" });
    checks.push({ name: "share target", status: "skipped", detail: "the shares could not be read" });
  }

  checks.push(
    header.height === 0n
      ? { name: "reward split", status: "skipped", detail: "the genesis block creates no subsidy" }
      : checkRewards(proof.rewards),
  );
  return { height: proof.height, hash: toHex(hash), checks };
}
