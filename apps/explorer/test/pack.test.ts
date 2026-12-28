import assert from "node:assert/strict";
import { test } from "node:test";

import { extend } from "../lib/chain-extend.ts";
import type { ChainBlock } from "../lib/chain.ts";
import { gaps, grow, pack, perTable, pulse, row, settled, size, tail, tipOf, winners } from "../lib/pack.ts";

const block = (height: number, over: Partial<ChainBlock> = {}): ChainBlock => ({
  height, hash: `h${height}`, timestamp: 1_000 + height * 120, table_id: height === 0 ? 0 : 1004 + (height % 2), rarity_bits: "0", difficulty_bits: "39.71", miner: height % 3 === 0 ? "a" : "b", tx_count: 0, share_count: 2, ...over,
});
const run = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => block(from + i));

test("a pack gives back the blocks it was made from, whatever their order", () => {
  const p = pack(run(5, 9).reverse());
  assert.equal(size(p), 5);
  assert.equal(tipOf(p), 9);
  assert.deepEqual(row(p, 2), { height: 7, timestamp: 1_840, table_id: 1005, share_count: 2, tx_count: 0, difficulty: 39.71, rarity: 0, miner: "b" });
  assert.equal(size(pack([])), 0);
});

test("a hole in the heights keeps the newest run", () => {
  const p = pack([...run(1, 3), ...run(6, 8)]);
  assert.deepEqual([p.from, size(p)], [6, 3]);
});

test("a clock that runs ahead never makes a block newer than the ones above it", () => {
  const p = pack([block(1), block(2, { timestamp: 9_999 }), block(3)]);
  assert.deepEqual(settled(p), [1_120, 1_360, 1_360]);
  assert.ok(gaps(p).every((g) => g.seconds >= 0));
});

test("the genesis block is neither mined nor timed", () => {
  const p = pack(run(0, 4));
  assert.deepEqual(gaps(p).map((g) => g.height), [2, 3, 4]);
  assert.equal([...perTable(p).values()].reduce((a, b) => a + b, 0), 4);
  assert.equal(winners(p).reduce((a, w) => a + w.blocks, 0), 4);
  assert.deepEqual(pulse(p), { seconds: 120, blocks: 3, shares: 10 });
});

test("live blocks are added one after the other, and a hole adds nothing", () => {
  const p = pack(run(1, 3));
  assert.equal(tipOf(grow(p, [block(5), block(4, { miner: "new" })])), 5);
  assert.equal(grow(p, [block(6)]), p);
  assert.equal(grow(p, [block(2)]), p);
  assert.deepEqual(tail(p, 2).id, p.id.slice(1));
});

test("the kept chain is extended to the tip, and read again above a reorganisation", async () => {
  let chain = run(0, 250);
  let calls = 0;
  const reader = { blocks: async ({ before, limit = 100 }: { before?: number; limit?: number }) => (calls++, chain.filter((b) => before === undefined || b.height < before).slice(-limit).reverse()) };
  const first = await extend([], reader, 5_000);
  assert.deepEqual(first.map((b) => b.height), chain.map((b) => b.height));
  chain = [...chain.slice(0, 249), block(249, { hash: "x249" }), block(250, { hash: "x250" }), block(251)];
  calls = 0;
  const next = await extend(first, reader, 5_000);
  assert.equal(calls, 1);
  assert.deepEqual(next, chain);
  assert.equal((await extend([], reader, 120)).length, 120);
});
