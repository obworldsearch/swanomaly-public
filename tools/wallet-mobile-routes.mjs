// Routes added to the browser context of the mobile screenshots (tools/wallet-mobile-shots.mjs). The mock of the public API
// (tools/wallet-mock-api.mjs) has no network documents and its blocks carry no usable table id: these routes add them, only in the
// page under test, so that the pulse card and the seals are checked with data of the real shape. The numbers are test data.
export const pulse = { mode: "full" }; // full | partial | network-only | none

const LAUNCH = [1004, 9001, 9004, 8006, 15001, 23012];
const json = (body, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });

export async function installRoutes(ctx, mock) {
  await ctx.route("**/v1/network", (r) =>
    r.fulfill(
      pulse.mode === "none"
        ? json({ error: "the network is unreachable" }, 502)
        : json({ height: mock.tip, node: null, window_blocks: 120, window_seconds: 360, window_shares: 0, mean_block_time_ms: 3040, difficulty_bits: "20", mean_difficulty_bits: "20", addresses_seen: 418, reorgs_seen: 0, reorgs_since: 0, series: [] }),
    ),
  );
  await ctx.route("**/v1/network/history*", (r) => {
    if (pulse.mode === "none" || pulse.mode === "network-only") return r.fulfill(json({ error: "not found" }, 404));
    const partial = pulse.mode === "partial";
    const points = Array.from({ length: 48 }, (_, i) => ({ height: 20 + i * 16, timestamp: 1_700_000_000 + i * 600, total: Math.round(6 + 412 * (i / 47) ** 1.6) }));
    return r.fulfill(
      json({ height: partial ? 500 : mock.tip, tip: mock.tip, complete: !partial, timestamp: 1_700_030_000, total: partial ? 131 : 418, roles: { miners: 3, share_holders: 5, senders: 9, recipients: 11 }, last_day: { blocks: 300, seconds: 86_400, new: 37 }, last_window: { blocks: 720, seconds: 2_160, new: 6 }, blocks_per_point: 16, points: partial ? points.slice(0, 30) : points, latest: [] }),
    );
  });
  const fix = (b) => ({ ...b, table_id: LAUNCH[b.height % LAUNCH.length], hash: `${b.hash}${"0".repeat(64)}`.slice(0, 64) });
  // The blocks a wallet won, for the seal collection, and the models of the launch tables with their training steps.
  await ctx.route(/\/rewards/, async (r) => {
    const res = await r.fetch().catch(() => null);
    const body = await res?.json().catch(() => null);
    if (!Array.isArray(body?.blocks)) return r.abort().catch(() => {});
    await r.fulfill({ response: res, contentType: "application/json", body: JSON.stringify({ ...body, blocks: body.blocks.map(fix) }) }).catch(() => {});
  });
  await ctx.route("**/v1/ai", (r) => r.fulfill(json({ models: [...LAUNCH.map((table_id, i) => ({ table_id, code: "", version: 120 + i * 17 })), { table_id: 8010, code: "SPA-10", training_only: true, version: 820 }] })));
  await ctx.route(/\/v1\/blocks(\?|\/)/, async (r) => {
    try {
      const res = await r.fetch();
      const body = await res.json().catch(() => null);
      if (Array.isArray(body)) return await r.fulfill({ response: res, contentType: "application/json", body: JSON.stringify(body.map(fix)) });
      if (body?.block) return await r.fulfill({ response: res, contentType: "application/json", body: JSON.stringify({ ...body, block: fix(body.block) }) });
      return await r.fulfill({ response: res });
    } catch {
      // The page closed or the request was cut while it was being answered: nothing to do.
      await r.abort().catch(() => {});
    }
  });
}
