// The explorer terminal: read-only commands over the public API. No wallet action exists here, and
// nothing is broadcast. Kept apart from the screen so that every command can be compared with the
// node's RPC on a devnet.
import type { Block, Client } from "@swanomaly/sdk";

import { attemptRate, formatRate, windowStats } from "./stats.ts";
import { type Verdict, verifyBlock } from "./verify.ts";

export interface Line {
  text: string;
  tone?: "ok" | "fail" | "muted";
}

/** The part of the SDK client the terminal may use: reads only. */
export type ReadClient = Pick<Client, "status" | "blocks" | "block" | "network" | "supply" | "proofs">;

export interface Context {
  client: ReadClient;
  /** Receives lines as they are produced. */
  print: (line: Line) => void;
  /** Set when the visitor stops a long command. */
  signal?: AbortSignal;
  /** Pause before retrying a rate-limited request. */
  wait?: (ms: number) => Promise<void>;
}

const MAX_LISTED = 100;
const MAX_STATS = 10_000;
const PAGE = 100;
/** Most blocks the API returns in one proofs request. */
const PROOF_PAGE = 25;
const RETRIES = 30;

export const HELP: [string, string][] = [
  ["help", "this list"],
  ["getinfo", "chain tip, block time, hashrate and supply"],
  ["blocks [count]", `latest blocks, newest first (10, at most ${MAX_LISTED})`],
  ["getblockhash <height>", "hash of the block at a height (alias: gbh)"],
  ["stats [N]", `blocks, shares, shares per block and block time over the last N blocks (100, at most ${MAX_STATS})`],
  ["verify <height>", "re-check one block in this browser: hash, ticket, paid shares, reward split"],
  ["verify all", "re-check every block from the genesis block (Stop ends it)"],
  ["clear", "empty the screen"],
];

const number = (n: number) => n.toLocaleString("en-US");

/** Cygnets as SWNM, exact. */
export function amount(cygnets: number): string {
  const c = BigInt(cygnets);
  const whole = (c / 100_000_000n).toLocaleString("en-US");
  const rest = (c % 100_000_000n).toString().padStart(8, "0").replace(/0+$/, "");
  return `${whole}${rest ? `.${rest}` : ""} SWNM`;
}

const seconds = (s: number | null) => (s === null ? "not enough blocks" : `${s.toFixed(1)} s`);

/** A whole number written in digits, or `null`. */
const integer = (word: string | undefined) => (word !== undefined && /^\d{1,15}$/.test(word) ? Number(word) : null);

/** Retries a request the API refused for its rate limit (HTTP 429). */
async function patiently<T>(context: Context, request: () => Promise<T>): Promise<T> {
  const wait = context.wait ?? ((ms: number) => new Promise<void>((done) => setTimeout(done, ms)));
  for (let attempt = 0; ; attempt++) {
    try {
      return await request();
    } catch (e) {
      if ((e as { status?: number }).status !== 429 || attempt >= RETRIES) throw e;
      await wait(1000);
    }
  }
}

/** The last `count` blocks, newest first. */
async function latest(context: Context, count: number): Promise<Block[]> {
  const out: Block[] = [];
  let before: number | undefined;
  while (out.length < count && !context.signal?.aborted) {
    const limit = Math.min(PAGE, count - out.length);
    const page = await patiently(context, () => context.client.blocks(before === undefined ? { limit } : { before, limit }));
    const oldest = page[page.length - 1];
    if (!oldest) break;
    out.push(...page);
    if (oldest.height === 0) break;
    before = oldest.height;
  }
  return out;
}

async function getinfo(context: Context) {
  const [status, network, supply] = await Promise.all([
    context.client.status(),
    context.client.network(),
    context.client.supply(),
  ]);
  const rows: [string, string][] = [
    ["network", network.node?.network ?? "unknown"],
    ["height", number(status.height)],
    ["tip", status.hash],
    ["average block time", `${seconds(network.window_blocks > 1 ? network.mean_block_time_ms / 1000 : null)} over ${number(network.window_blocks)} blocks`],
    ["hashrate (estimate)", formatRate(attemptRate(network.series))],
    ["shares per block", network.window_blocks ? (network.window_shares / network.window_blocks).toFixed(2) : "no block"],
    ["circulating supply", amount(supply.circulating_supply)],
    ["total supply", amount(supply.total_supply)],
    ["maximum supply", amount(supply.max_supply)],
    ["burned", amount(supply.burned)],
    ["founder vesting (locked)", amount(supply.founder_vesting_locked)],
    ["testnet vesting (locked)", amount(supply.testnet_vesting_locked)],
  ];
  for (const [name, value] of rows) context.print({ text: `${name.padEnd(26)}${value}` });
}

async function list(context: Context, count: number) {
  for (const b of await latest(context, count)) {
    context.print({
      text: `${String(b.height).padStart(8)}  ${b.hash}  table ${b.table_id}  ${b.rarity_bits} bits  ${b.share_count} shares`,
    });
  }
}

async function stats(context: Context, count: number) {
  const s = windowStats(await latest(context, count));
  context.print({ text: `blocks                    ${number(s.blocks)}` });
  context.print({ text: `shares paid               ${number(s.shares)}` });
  context.print({ text: `shares per block          ${s.sharesPerBlock.toFixed(2)}` });
  context.print({ text: `average block time        ${seconds(s.meanBlockSeconds)}` });
}

function report(context: Context, verdict: Verdict) {
  context.print({ text: `block ${number(verdict.height)}  ${verdict.hash}` });
  for (const check of verdict.checks) {
    const mark = check.status === "ok" ? "pass" : check.status === "fail" ? "FAIL" : "not checked";
    context.print({
      text: `  ${check.name.padEnd(18)}${mark.padEnd(13)}${check.detail}`,
      ...(check.status === "ok" ? { tone: "ok" as const } : check.status === "fail" ? { tone: "fail" as const } : { tone: "muted" as const }),
    });
  }
}

const LIMITS: Line[] = [
  { text: "Not checked here: the replay of the winning attempt itself. Every node runs the table's reference simulator from the block's template and nonce and compares the trace digest; you can do the same with the nonce shown on the block page.", tone: "muted" },
  { text: "The data comes from this same server: these checks show that it is consistent, not that the server is honest.", tone: "muted" },
];

async function verifyOne(context: Context, height: number) {
  // The block below is fetched too, so that the link to it is checked against re-computed bytes.
  const from = Math.max(0, height - 1);
  const proofs = await patiently(context, () => context.client.proofs(from, height - from + 1));
  const target = proofs.find((p) => p.height === height);
  if (!target) {
    context.print({ text: `no block at height ${height}`, tone: "fail" });
    return;
  }
  const parent = proofs.find((p) => p.height === height - 1);
  report(context, verifyBlock(target, parent ? verifyBlock(parent, null).hash : null));
  for (const line of LIMITS) context.print(line);
}

async function verifyAll(context: Context) {
  const { height: tip } = await context.client.status();
  const counts = new Map<string, { ok: number; fail: number; skipped: number }>();
  let previous: string | null = null;
  let checked = 0;
  let failures = 0;
  context.print({ text: `re-checking blocks 0 to ${number(tip)} …`, tone: "muted" });
  for (let from = 0; from <= tip && !context.signal?.aborted; from += PROOF_PAGE) {
    const proofs = await patiently(context, () => context.client.proofs(from, Math.min(PROOF_PAGE, tip - from + 1)));
    if (proofs.length === 0 || proofs[0]!.height !== from) throw new Error(`the server sent no block at height ${from}`);
    for (const proof of proofs) {
      // A hole in the heights would silently skip blocks.
      if (proof.height !== checked) throw new Error(`expected block ${checked}, the server sent ${proof.height}`);
      const verdict = verifyBlock(proof, previous);
      previous = verdict.hash;
      checked += 1;
      for (const check of verdict.checks) {
        const c = counts.get(check.name) ?? { ok: 0, fail: 0, skipped: 0 };
        c[check.status] += 1;
        counts.set(check.name, c);
        if (check.status === "fail") {
          failures += 1;
          if (failures <= 20) context.print({ text: `block ${proof.height}  ${check.name}: ${check.detail}`, tone: "fail" });
        }
      }
    }
    if (checked % 500 === 0) context.print({ text: `${number(checked)} blocks re-checked`, tone: "muted" });
  }
  context.print({ text: `${"check".padEnd(20)}${"pass".padStart(10)}${"FAIL".padStart(8)}${"not checked".padStart(14)}` });
  for (const [name, c] of counts) {
    context.print({ text: `${name.padEnd(20)}${String(c.ok).padStart(10)}${String(c.fail).padStart(8)}${String(c.skipped).padStart(14)}` });
  }
  const complete = checked === tip + 1;
  context.print(
    failures > 0
      ? { text: `${failures} check(s) FAILED over ${number(checked)} blocks`, tone: "fail" }
      : complete
        ? { text: `no check failed over ${number(checked)} blocks (see the not checked column)`, tone: "ok" }
        : { text: `stopped after ${number(checked)} of ${number(tip + 1)} blocks: the chain is not fully checked`, tone: "muted" },
  );
  for (const line of LIMITS) context.print(line);
}

/** Runs one command line. Errors are printed, never thrown. */
export async function run(input: string, context: Context): Promise<void> {
  const [command = "", argument, extra] = input.trim().split(/\s+/);
  const usage = (text: string) => context.print({ text: `usage: ${text}`, tone: "fail" });
  try {
    switch (command.toLowerCase()) {
      case "":
        return;
      case "help":
        for (const [name, what] of HELP) context.print({ text: `${name.padEnd(24)}${what}` });
        return;
      case "getinfo":
        return await getinfo(context);
      case "blocks": {
        const n = argument === undefined ? 10 : integer(argument);
        if (n === null || n < 1 || n > MAX_LISTED || extra) return usage(`blocks [1..${MAX_LISTED}]`);
        return await list(context, n);
      }
      case "getblockhash":
      case "gbh": {
        const h = integer(argument);
        if (h === null || extra) return usage("getblockhash <height>");
        context.print({ text: (await context.client.block(h)).block.hash });
        return;
      }
      case "stats": {
        const n = argument === undefined ? 100 : integer(argument);
        if (n === null || n < 1 || n > MAX_STATS || extra) return usage(`stats [1..${MAX_STATS}]`);
        return await stats(context, n);
      }
      case "verify": {
        if (argument?.toLowerCase() === "all" && !extra) return await verifyAll(context);
        const h = integer(argument);
        if (h === null || extra) return usage("verify <height> | verify all");
        return await verifyOne(context, h);
      }
      default:
        context.print({ text: `unknown command "${command}". Type help.`, tone: "fail" });
    }
  } catch (e) {
    const status = (e as { status?: number }).status;
    context.print({ text: status === 404 ? "not found" : `error: ${(e as Error).message}`, tone: "fail" });
  }
}
