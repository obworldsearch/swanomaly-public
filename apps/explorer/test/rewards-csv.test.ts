// The CSV of an address holds every reward once, whatever the two lists of the API weigh on each page.
import assert from "node:assert/strict";
import { test } from "node:test";

import { allRewards, complete, REWARDS_PAGE } from "../lib/rewards-csv.ts";

const block = (height: number) => ({ height, hash: "aa", timestamp: height, reward: 2, listing_reward: 1 });
const share = (height: number) => ({ height, timestamp: height, shares: 1, amount: 1 });

test("every page is read, and nothing is counted twice", async () => {
  const blocks = Array.from({ length: 30 }, (_, i) => block(990 - i * 33));
  const shares = Array.from({ length: 730 }, (_, i) => share(1000 - i));
  let reads = 0;
  const { rewards, cut } = await allRewards(async ({ before = Infinity, limit }) => {
    reads += 1;
    const page = <T extends { height: number }>(l: T[]) => l.filter((x) => x.height < before).slice(0, limit);
    return { blocks: page(blocks), shares: page(shares) };
  });
  assert.equal(cut, false);
  assert.ok(reads >= Math.ceil(730 / REWARDS_PAGE));
  assert.deepEqual(rewards.blocks.map((b) => b.height), blocks.map((b) => b.height));
  assert.deepEqual(rewards.shares.map((s) => s.height), shares.map((s) => s.height));
});

test("a history longer than the limit is cut, and says so", async () => {
  const shares = Array.from({ length: 1000 }, (_, i) => share(1000 - i));
  const { rewards, cut } = await allRewards(async ({ before = Infinity, limit }) => ({ blocks: [], shares: shares.filter((s) => s.height < before).slice(0, limit) }), 2);
  assert.equal(cut, true);
  assert.ok(rewards.shares.length >= REWARDS_PAGE);
});

test("an answer without the part of the builder is not complete", () => {
  assert.equal(complete({ blocks: [block(1)], shares: [] }), true);
  assert.equal(complete({ blocks: [{ height: 1, hash: "aa", timestamp: 1, reward: 2 }], shares: [] }), false);
});
