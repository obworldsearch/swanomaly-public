// The home page's live chain scene: pure logic only (the canvas itself is checked in the browser).
import assert from "node:assert/strict";
import { test } from "node:test";

import { FAMILIES, GROUP_NAMES } from "@swanomaly/ui";

import { RECORDED_BLOCKS, RECORDED_TIP, replayTimeline } from "../lib/recorded.ts";
import {
  FAMILY_GROUPS,
  FrameGovernor,
  GROUP_ORDER,
  GROUP_SHORT,
  GROUP_TOKEN,
  STAGE,
  bezier,
  buildLinks,
  buildScene,
  chainX,
  controlPoint,
  distinctWinners,
  figure,
  groupOfTable,
  originOf,
  paidShares,
  tablesByGroup,
  tick,
} from "../lib/scene.ts";
import { chooseMode, type Signals } from "../lib/mode.ts";
import { LAUNCH_TABLES } from "../lib/site.ts";

const ALL_ON: Signals = { reducedMotion: false, saveData: false, deviceMemory: 8, cores: 8, batteryLow: false, noCanvas: false };
const launch = LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code }));

test("the scene's family list is the protocol's: 29 families in 8 groups, same order and names", () => {
  assert.equal(FAMILY_GROUPS.length, FAMILIES.length);
  FAMILIES.forEach((f, i) => assert.equal(FAMILY_GROUPS[i], f.group, `${f.code}`));
  assert.deepEqual([...GROUP_ORDER], Object.keys(GROUP_NAMES));
  for (const g of GROUP_ORDER) {
    assert.ok(GROUP_TOKEN[g].startsWith("--theme-family-"), g);
    assert.ok(GROUP_SHORT[g].length > 0, g);
  }
});

test("a table id maps to its group; the genesis block and unknown ids map to none", () => {
  assert.equal(groupOfTable(1003), "earth");
  assert.equal(groupOfTable(4001), "water");
  assert.equal(groupOfTable(14001), "infrastructure");
  assert.equal(groupOfTable(23012), "science");
  assert.equal(groupOfTable(0), null);
  assert.equal(groupOfTable(999), null);
  assert.equal(groupOfTable(99_000), null);
  assert.equal(groupOfTable(Number.NaN), null);
});

test("the seven launch tables light four clusters honestly: the other four families are drawn dim", () => {
  const by = tablesByGroup(launch);
  assert.equal(Object.values(by).reduce((n, l) => n + l.length, 0), 7);
  const scene = buildScene("wide", by);
  assert.equal(scene.clusters.length, 8);
  const active = scene.clusters.filter((c) => c.active).map((c) => c.group).sort();
  assert.deepEqual(active, ["earth", "economy", "science", "space"]);
  const space = scene.clusters.find((c) => c.group === "space")!;
  assert.deepEqual(space.stars.filter((s) => s.table).map((s) => s.table!.code).sort(), ["SPA-06", "SWX-01", "SWX-04"]);
  const earth = scene.clusters.find((c) => c.group === "earth")!;
  assert.deepEqual(earth.stars.filter((s) => s.table).map((s) => s.table!.code).sort(), ["ATM-03", "ATM-04"]);
});

test("the scene is deterministic and every cluster sits inside its stage, apart from the others", () => {
  for (const v of ["wide", "tall"] as const) {
    const a = buildScene(v, tablesByGroup(launch));
    const b = buildScene(v, tablesByGroup(launch));
    assert.deepEqual(a, b);
    const { w, h } = STAGE[v];
    for (const c of a.clusters) {
      assert.ok(c.cx - c.radius >= 0 && c.cx + c.radius <= w, `${v} ${c.group} x`);
      assert.ok(c.cy - c.radius >= 0 && c.cy + c.radius < a.chain.y - 40, `${v} ${c.group} y above the chain`);
      assert.ok(c.edges.length > c.stars.length / 2, `${v} ${c.group} edges`);
    }
    for (const p of a.clusters) for (const q of a.clusters) if (p !== q) assert.ok(Math.hypot(p.cx - q.cx, p.cy - q.cy) > (p.radius + q.radius) * 0.9, `${v} ${p.group}/${q.group} overlap`);
    assert.ok(a.chain.headX + a.chain.gap < w);
  }
});

test("a block leaves from the star of its own table", () => {
  const scene = buildScene("wide", tablesByGroup(launch));
  const o = originOf(scene, 1003)!;
  const star = scene.clusters.find((c) => c.group === "earth")!.stars.find((s) => s.table?.id === 1003)!;
  assert.deepEqual([o.x, o.y, o.group], [star.x, star.y, "earth"]);
  assert.equal(originOf(scene, 0), null);
  // A table outside the launch set still leaves from its group's cluster.
  assert.equal(originOf(scene, 17001)?.group, "life");
});

test("the travelling light starts at its table, ends on the chain, and the chain slides one gap", () => {
  const p0: [number, number] = [150, 175];
  const p2: [number, number] = [700, 560];
  const c = controlPoint(p0, p2);
  assert.deepEqual(bezier(p0, c, p2, 0), p0);
  const end = bezier(p0, c, p2, 1);
  assert.ok(Math.abs(end[0] - p2[0]) < 1e-9 && Math.abs(end[1] - p2[1]) < 1e-9);
  const mid = bezier(p0, c, p2, 0.5);
  assert.ok(mid[1] < (p0[1] + p2[1]) / 2, "the arc bends away from the chain");
  const chain = buildScene("wide", {}).chain;
  assert.equal(chainX(chain, 0), chain.headX);
  assert.equal(chainX(chain, 1), chain.headX - chain.gap);
  assert.equal(chainX(chain, 0, 1), chain.headX + chain.gap, "a new block lands on the ghost slot");
  assert.equal(chainX(chain, 1, 1), chain.headX, "the old head holds its place while the new one lands");
});

test("unknown figures are shown as Unknown, never as 0", () => {
  assert.equal(figure(null), "Unknown");
  assert.equal(figure(undefined), "Unknown");
  assert.equal(figure(Number.NaN), "Unknown");
  assert.equal(figure(0), "0");
  assert.equal(figure(12_345), "12,345");
  assert.equal(tick(0, 100, 0), 0);
  assert.equal(tick(0, 100, 1), 100);
  assert.ok(tick(0, 100, 0.3) > 30, "the count-up eases out");
});

test("winners and shares come from the blocks the page holds, or are unknown", () => {
  assert.equal(distinctWinners([]), null);
  assert.equal(paidShares([]), null);
  const blocks = [
    { height: 3, table_id: 1003, miner: "a", share_count: 2 },
    { height: 2, table_id: 1003, miner: "b", share_count: 0 },
    { height: 1, table_id: 1003, miner: "a", share_count: 5 },
  ];
  assert.equal(distinctWinners(blocks), 2);
  assert.equal(paidShares(blocks), 7);
  assert.equal(paidShares([{ height: 1, table_id: 1 }]), null);
});

test("the scene moves only when the machine and the settings allow it", () => {
  assert.deepEqual(chooseMode(ALL_ON), { animate: true, reason: "" });
  assert.equal(chooseMode({ ...ALL_ON, reducedMotion: true }).animate, false);
  assert.equal(chooseMode({ ...ALL_ON, saveData: true }).animate, false);
  assert.equal(chooseMode({ ...ALL_ON, batteryLow: true }).reason, "battery saver");
  assert.equal(chooseMode({ ...ALL_ON, deviceMemory: 2 }).animate, false);
  assert.equal(chooseMode({ ...ALL_ON, deviceMemory: null, cores: null }).animate, true, "unknown capabilities do not block the scene");
  assert.equal(chooseMode({ ...ALL_ON, cores: 2 }).animate, false);
  assert.equal(chooseMode({ ...ALL_ON, noCanvas: true }).reason, "no canvas");
  assert.equal(chooseMode({ ...ALL_ON, reducedMotion: true, saveData: true }).reason, "reduced motion", "reduced motion wins");
});

test("the frame governor drops to the still image only after two slow stretches", () => {
  const fast = new FrameGovernor();
  for (let i = 0; i < 600; i++) assert.equal(fast.push(16.7), false);
  const slow = new FrameGovernor();
  let dropped = -1;
  for (let i = 0; i < 400; i++) if (slow.push(70) && dropped < 0) dropped = i;
  assert.ok(dropped > 0, "a scene stuck at 14 fps is dropped");
  assert.ok(dropped < 24 + 90 * 2 + 1, `dropped within two windows (frame ${dropped})`);
  // One slow stretch, then recovery: no drop. Hidden-tab stalls are ignored.
  const wobble = new FrameGovernor();
  let any = false;
  for (let i = 0; i < 24; i++) wobble.push(16);
  for (let i = 0; i < 90; i++) any ||= wobble.push(60);
  for (let i = 0; i < 300; i++) any ||= wobble.push(i % 50 === 0 ? 4_000 : 16);
  assert.equal(any, false);
});

test("the replay keeps the recorded order and bounded gaps, and ends on the recorded tip", () => {
  const steps = replayTimeline(RECORDED_BLOCKS);
  assert.equal(steps.length, RECORDED_BLOCKS.length);
  assert.equal(steps[0]!.at, 0);
  for (let i = 1; i < steps.length; i++) {
    const gap = steps[i]!.at - steps[i - 1]!.at;
    assert.ok(gap >= 2600 && gap <= 7000, `gap ${gap}`);
    assert.ok(steps[i]!.height === steps[i - 1]!.height + 1, "heights follow each other");
  }
  const last = steps.at(-1)!;
  assert.equal(last.height, RECORDED_TIP.height);
  assert.equal(last.tableId, RECORDED_TIP.tableId);
  for (const [, tableId] of RECORDED_BLOCKS) assert.ok(groupOfTable(tableId), `recorded table ${tableId} has a group`);
});

test("the tall stage reads as a constellation: a winding path with joined clusters, not two columns", () => {
  const tall = buildScene("tall", tablesByGroup(launch));
  const wide = buildScene("wide", tablesByGroup(launch));
  // Not a grid: the centres use many different x positions and no two share a row.
  const xs = new Set(tall.clusters.map((c) => Math.round(c.cx / 40)));
  assert.ok(xs.size >= 6, `only ${xs.size} distinct columns`);
  const ys = tall.clusters.map((c) => c.cy).sort((a, b) => a - b);
  for (let i = 1; i < ys.length; i++) assert.ok(ys[i]! - ys[i - 1]! >= 60, "rows are staggered");
  // The lines join every cluster to the others, from rim to rim.
  assert.deepEqual(wide.links, []);
  const links = buildLinks(tall.clusters);
  assert.deepEqual(links, tall.links);
  assert.ok(links.length >= tall.clusters.length - 1);
  const seen = new Set([0]);
  for (let pass = 0; pass < tall.clusters.length; pass++) for (const l of links) if (seen.has(l.a) || seen.has(l.b)) (seen.add(l.a), seen.add(l.b));
  assert.equal(seen.size, tall.clusters.length, "the lines connect every cluster");
  for (const l of links) {
    const p = tall.clusters[l.a]!;
    const d = Math.hypot(l.x1 - p.cx, l.y1 - p.cy);
    assert.ok(Math.abs(d - p.radius * 0.8) < 1e-6, "a line leaves from inside the rim");
  }
});
