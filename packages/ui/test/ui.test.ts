// @swanomaly/ui: formatting, and the families and protocol constants checked against the Rust sources
// (so the public apps cannot drift from the chain).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import * as P from "../src/protocol.ts";
import { FAMILIES, swnm, ago, hashrate, oneIn, short, utc } from "../src/index.ts";

const root = new URL("../../../", import.meta.url);
const rust = (path: string) => readFileSync(new URL(path, root), "utf8");

test("hashrate uses H/s with SI prefixes", () => {
  assert.equal(hashrate(0), "0 H/s");
  assert.equal(hashrate(647), "647 H/s");
  assert.equal(hashrate(48_781), "48.78 kH/s");
  assert.equal(hashrate(389_309), "389.31 kH/s");
  assert.equal(hashrate(1_700_450), "1.7 MH/s");
  assert.equal(hashrate(2e12), "2 TH/s");
  assert.equal(hashrate(3e18), "3 EH/s");
});

test("amounts, rarity, time and shortening", () => {
  assert.equal(swnm(500_000_000), "5 SWNM");
  assert.equal(swnm(123_456_789n), "1.23456789 SWNM");
  assert.equal(swnm(2_000_000_000_000_000n), "20,000,000 SWNM");
  assert.equal(oneIn("8.00"), "1 in 2^8.00 attempts");
  assert.equal(ago(100, 130), "30 s ago");
  assert.equal(short("a".repeat(64)), "aaaaaa…aaaaaa");
  assert.equal(utc(0), "1970-01-01 00:00:00 UTC");
});

test("the 29 families match swanomaly-primitives (order, code, name)", () => {
  const src = rust("crates/swanomaly-primitives/src/family.rs");
  const rows = [...src.matchAll(/^\s+\w+ = (\d+), "([A-Z]{3})", "([^"]+)", (\w+);$/gm)].map((m) => ({
    ordinal: Number(m[1]),
    code: m[2],
    name: m[3],
    group: m[4],
  }));
  assert.equal(rows.length, 29);
  const groups: Record<string, string> = {
    EarthAndClimate: "earth",
    WaterAndOcean: "water",
    Space: "space",
    InfrastructureAndMobility: "infrastructure",
    EnergyAndIndustry: "energy",
    EconomyAndSociety: "economy",
    LifeAndHealth: "life",
    ScienceAndEmergence: "science",
  };
  for (const r of rows) {
    const f = FAMILIES[r.ordinal - 1];
    assert.deepEqual(f && { ordinal: f.ordinal, code: f.code, name: f.name, group: f.group }, {
      ordinal: r.ordinal,
      code: r.code,
      name: r.name,
      group: groups[r.group ?? ""],
    });
  }
});

test("protocol constants match swanomaly-primitives::params", () => {
  const src = rust("crates/swanomaly-primitives/src/params.rs");
  const value = (name: string): number => {
    const m = new RegExp(`pub const ${name}: \\w+ = ([0-9_]+)( \\* CYGNETS_PER_SWNM)?;`).exec(src);
    assert.ok(m, `${name} not found`);
    return Number(m[1]?.replaceAll("_", ""));
  };
  assert.equal(value("CYGNETS_PER_SWNM"), P.CYGNETS_PER_SWNM);
  assert.equal(value("MAX_SUPPLY"), P.MAX_SUPPLY_SWNM);
  assert.equal(value("MINING_CAP"), P.MINING_CAP_SWNM);
  assert.equal(value("TESTNET_ALLOCATION"), P.TESTNET_ALLOCATION_SWNM);
  assert.equal(value("INITIAL_SUBSIDY"), P.INITIAL_SUBSIDY_SWNM);
  assert.equal(value("ERA_LENGTH"), P.ERA_LENGTH);
  assert.equal(value("TARGET_BLOCK_TIME"), P.TARGET_BLOCK_TIME);
  assert.equal(value("BPS_DENOMINATOR"), P.BPS_DENOMINATOR);
  assert.equal(value("DEV_FUND_BPS"), P.DEV_FUND_BPS);
  assert.equal(value("LAUNCH_DEV_FUND_BPS"), P.LAUNCH_DEV_FUND_BPS);
  assert.equal(value("LAUNCH_FUND_BLOCKS"), P.LAUNCH_FUND_BLOCKS);
  assert.equal(P.MINER_BPS, 9_000, "miners take 90% of every subsidy (ADR 0140)");
  assert.equal(value("WINNER_BPS_OF_M"), P.WINNER_BPS_OF_M);
  assert.equal(value("ROUND_POOL_BPS_OF_M"), P.ROUND_POOL_BPS_OF_M);
  assert.equal(value("FEE_BURN_BPS"), P.FEE_BURN_BPS);
  assert.equal(value("MAX_PAID_SHARES"), P.MAX_PAID_SHARES);
  assert.equal(value("SHARE_POOL_SLOTS"), P.SHARE_POOL_SLOTS);
  assert.equal(P.MINING_CAP_SWNM + P.TESTNET_ALLOCATION_SWNM, P.MAX_SUPPLY_SWNM);
  assert.equal(value("SLOW_START_BLOCKS"), P.SLOW_START_BLOCKS);
  assert.equal(value("SLOW_START_INITIAL_BPS"), P.SLOW_START_INITIAL_BPS);
  // The coins the slow start skips (ADR 0087), recomputed block by block and compared with the
  // figure the consensus tests assert.
  const full = BigInt(P.INITIAL_SUBSIDY_SWNM) * BigInt(P.CYGNETS_PER_SWNM);
  const ramp = BigInt(P.SLOW_START_BLOCKS);
  const start = BigInt(P.SLOW_START_INITIAL_BPS);
  let skipped = 0n;
  for (let h = 1n; h < ramp; h++) skipped += full - (full * ((10_000n - start) * h + ramp * start)) / (ramp * 10_000n);
  assert.equal(skipped, BigInt(P.SLOW_START_UNEMITTED_CYGNETS));
  assert.match(rust("crates/swanomaly-consensus/src/emission.rs"), /assert_eq!\(lost, 2_699_875_010_400\);/);
  assert.equal(P.MAX_MINED_SWNM.toFixed(6), "19773001.249896");
  assert.ok(P.MAX_MINED_SWNM + P.TESTNET_ALLOCATION_SWNM < P.MAX_SUPPLY_SWNM);
  assert.equal(value("BLOCKS_PER_DAY"), P.BLOCKS_PER_DAY);
  assert.equal(value("SPONSOR_DURATION_MIN"), P.SPONSOR_DURATION_MIN);
  assert.equal(value("SPONSOR_DURATION_MAX"), P.SPONSOR_DURATION_MAX);
});
