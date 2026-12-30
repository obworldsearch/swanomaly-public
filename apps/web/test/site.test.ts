// The website's public numbers come from @swanomaly/ui, which the ui tests check against the chain.
import assert from "node:assert/strict";
import { test } from "node:test";

import { ERA_LENGTH, FAMILIES, INITIAL_SUBSIDY_SWNM, MAX_SUPPLY_SWNM, eraYears } from "@swanomaly/ui";

test("the token page's figures", () => {
  assert.equal(MAX_SUPPLY_SWNM, 20_000_000);
  assert.equal(INITIAL_SUBSIDY_SWNM / 2 ** 3, 1.25);
  assert.equal(Math.round(eraYears() * 10) / 10, 3.8);
  assert.equal(ERA_LENGTH, 1_000_000);
  assert.equal(FAMILIES.length, 29);
});

test("the download page publishes the committed release key and recognises systems", async () => {
  const { readFileSync } = await import("node:fs");
  const { RELEASE_KEY_ID, RELEASE_PUBLIC_KEY, megabytes, platformOf } = await import("../lib/release.ts");
  const pub = readFileSync(new URL("../../../tools/release/keys/swanomaly-release-mainnet.pub", import.meta.url), "utf8").split("\n");
  assert.equal(pub[0], `untrusted comment: minisign public key ${RELEASE_KEY_ID}`);
  assert.equal(pub[1], RELEASE_PUBLIC_KEY);
  assert.ok(pub[0]!.endsWith(RELEASE_KEY_ID));
  assert.equal(platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"), "windows");
  assert.equal(platformOf("Mozilla/5.0 (Linux; Android 14; Pixel 8)"), "android");
  assert.equal(platformOf("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)"), null);
  assert.equal(platformOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)"), "macos");
  assert.equal(platformOf("Mozilla/5.0 (X11; Linux x86_64)"), "linux");
  assert.equal(megabytes(10_485_760), "10.0");
});

// ---- The pages of the site -------------------------------------------------------------------------------------------
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const ROOT = new URL("../", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");

function sources(dir: string): string[] {
  return readdirSync(join(ROOT, dir)).flatMap((name) => {
    const path = `${dir}/${name}`; // forward slashes on every system: the tests below compare these names with "lib/site.ts" and the like
    if (statSync(join(ROOT, path)).isDirectory()) return name === "node_modules" || name === ".next" ? [] : sources(path);
    return /\.(tsx?|css)$/.test(name) ? [path] : [];
  });
}
const SITE_SOURCES = [...sources("app"), ...sources("components"), ...sources("lib")];
const text = (p: string) => readFileSync(join(ROOT, p), "utf8");

test("every page of the site list has a page file, and every navigation link is in the list", async () => {
  const { ALL_PATHS, FOOTER, NAV_MAIN, NAV_MORE } = await import("../lib/site.ts");
  for (const p of ALL_PATHS) {
    const dir = p === "/" ? "app" : `app${p}`;
    const dynamicLegal = p.startsWith("/legal/") && p !== "/legal";
    assert.ok(dynamicLegal || existsSync(join(ROOT, dir, "page.tsx")), `no page file for ${p}`);
  }
  const links = [...NAV_MAIN, ...NAV_MORE, ...FOOTER.flatMap((c) => c.links)].filter((l) => !l.external);
  for (const l of links) assert.ok(ALL_PATHS.includes(l.href), `navigation links to ${l.href}, which is not in ALL_PATHS`);
});

test("the footer links to the public source repository and to no other code host page", async () => {
  const { FOOTER, SOURCE_URL, linkTarget } = await import("../lib/site.ts");
  assert.equal(SOURCE_URL, "https://github.com/obworldsearch/swanomaly-public");
  assert.equal(linkTarget("source"), SOURCE_URL);
  const source = FOOTER.flatMap((c) => c.links).filter((l) => l.external === "source");
  assert.equal(source.length, 1);
  assert.equal(source[0]?.label, "Source code");
});

test("every legal page of the list is written, and none keeps a placeholder", async () => {
  const { ALL_PATHS } = await import("../lib/site.ts");
  const legal = text("lib/legal-content.tsx"); // a .tsx file cannot be imported by node --test
  for (const p of ALL_PATHS.filter((x) => x.startsWith("/legal/"))) assert.ok(legal.includes(`slug: "${p.slice(7)}"`), `no legal text for ${p}`);
  const all = SITE_SOURCES.map(text).join("\n");
  // The source code is public under the Apache License: no legal text may reserve the software as a whole.
  assert.ok(!/may not be reproduced|(the apps, )?their code, designs/.test(legal), "a legal text contradicts the open source licence");
  assert.equal(legal.match(/href=\{SOURCE_URL\}/g)?.length, 2);
  assert.ok(!/\[(COMPANY|ADDRESS|EMAIL|DOMAIN|DATE|FOUNDER TO CONFIRM|UNVERIFIED)[^\]]*\]/.test(all), "a legal placeholder is left in the site");
  assert.ok(!/lorem ipsum|intentionally empty|written with the first release|to be written/i.test(all), "an empty-page marker is left in the site");
});

test("the launch tables match the chain's table ids", async () => {
  const { LAUNCH_TABLES } = await import("../lib/site.ts");
  // ADR 0157 and ADR 0166: the mainnet launch set is seven tables (the same list as LAUNCH_TABLES in crates/swanomaly-node/src/genesis_file.rs).
  assert.equal(LAUNCH_TABLES.length, 7);
  assert.deepEqual(LAUNCH_TABLES.map((t) => t.code), ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"]);
  for (const t of LAUNCH_TABLES) {
    const [code, n] = t.code.split("-") as [string, string];
    const fam = FAMILIES.find((f) => f.code === code);
    assert.ok(fam, `${t.code}: unknown family`);
    assert.equal(t.id, fam.ordinal * 1000 + Number(n), `${t.code}: table id`);
  }
  for (const t of LAUNCH_TABLES) assert.ok(t.cuda && t.learns, `${t.code}: every launch table has a CUDA engine and a stated real-data task`);
});

test("the launch set is the one of the node, and the real-data wording keeps its limits", async () => {
  const { LAUNCH_TABLES, DATA_CREDITS } = await import("../lib/site.ts");
  const rust = readFileSync(join(ROOT, "../../crates/swanomaly-node/src/genesis_file.rs"), "utf8");
  const list = /pub const LAUNCH_TABLES: \[&str; (\d+)\] = \[([^\]]*)\]/.exec(rust);
  assert.ok(list, "the node's launch list is not found");
  assert.equal(Number(list[1]), LAUNCH_TABLES.length);
  assert.deepEqual([...list[2]!.matchAll(/"([A-Z]{3}-\d\d)"/g)].map((m) => m[1]).sort(), LAUNCH_TABLES.map((t) => t.code).sort());
  const learns = LAUNCH_TABLES.map((t) => t.learns).join("\n");
  const credits = DATA_CREDITS.join("\n");
  // The Kepler task is described exactly as ADR 0166 words it; neither vetting task is a planet search.
  assert.ok(learns.includes("a vetting task on public Kepler candidates: it predicts the catalogue's confirmed or false-positive disposition for stars held out at random"));
  assert.ok(learns.includes("a vetting task on public TESS candidates"));
  assert.ok(!/\b(find|finds|found|discover)\b[^.]*planet/i.test(learns + credits));
  // Data providers are credited and none is presented as an endorsement.
  assert.ok(credits.includes("Lissauer et al. 2024") && credits.includes("Guerrero et al. 2021") && credits.includes("CC BY 4.0"));
  assert.ok(credits.includes("The authors and MAST do not endorse"));
  assert.ok(credits.includes("CERN and the CMS experiment do not endorse"));
  assert.ok(!/\bscore|skill|AUC|\+0\.\d/i.test(learns + credits), "no model score goes in a public text");
});

test("honesty rules: no yield or price words, no other project name, no server address, no discovery claim", () => {
  for (const p of SITE_SOURCES) {
    const src = text(p).replace(/\/\/.*$/gm, "");
    for (const [re, why] of [
      [/\b(APY|ROI)\b/, "yield word"],
      [/passive income|risk-free|limited time|to the moon|\bpump\b|early = rich/i, "forbidden marketing word"],
      [/\bguaranteed\b/i, "promise word"],
      [new RegExp(["neural", "engine", "byte", "|\\bN", "EB\\b"].join(""), "i"), "another project name must never appear"],
      [/\b(?!127\.0\.0\.1|0\.0\.0\.0)\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/, "an IP address"],
      [/we (have )?(made|found|confirmed) (a |an |our )?(scientific )?discover/i, "a discovery claim"],
    ] as const) {
      assert.ok(!re.test(src), `${p}: ${why}`);
    }
  }
});

test("the proxy knows every family code and every legal text, and nothing else", async () => {
  const { FAMILY_SLUGS, isMissingPage } = await import("../lib/site.ts");
  assert.deepEqual([...FAMILY_SLUGS].sort(), FAMILIES.map((f) => f.code.toLowerCase()).sort());
  for (const ok of ["/domains/atm", "/domains", "/legal/terms", "/legal", "/mine"]) assert.equal(isMissingPage(ok), false, ok);
  for (const bad of ["/domains/zzz", "/domains/atm/x", "/legal/nope", "/legal/terms/x"]) assert.equal(isMissingPage(bad), true, bad);
});

// The site keeps its wording to what the chain does today. The legal texts are the one exception: they are not edited here.
test("no page, component, style, metadata or library of the site uses wording outside its published scope", async () => {
  const FORBIDDEN = new RegExp(["calibrat", "provisional", "10\\^8"].join("|"), "i");
  const LEGAL = (p: string) => p.startsWith("app/legal/") || p === "lib/legal-content.tsx";
  for (const p of SITE_SOURCES.filter((x) => !LEGAL(x))) {
    const src = text(p);
    const hit = FORBIDDEN.exec(src);
    assert.ok(!hit, `${p}: forbidden wording "${hit?.[0]}" near "${src.slice(Math.max(0, (hit?.index ?? 0) - 40), (hit?.index ?? 0) + 60).replace(/\s+/g, " ")}"`);
  }
  for (const f of ["next.config.ts", "proxy.ts"]) if (existsSync(join(ROOT, f))) assert.ok(!FORBIDDEN.test(text(f)), `${f} mentions calibration`);
  const site = await import("../lib/site.ts");
  assert.ok(!("PROVISIONAL" in site), "the PROVISIONAL constant is gone");
  assert.ok(!/calibrat/i.test(JSON.stringify(site.LAUNCH_TABLES)));
  assert.ok(!SITE_SOURCES.filter((x) => !LEGAL(x)).some((x) => text(x).includes("#calibration")), "a link to the removed section is left");
});

test("the network facts come from one module and agree with the chain's own constants", async () => {
  const { NETWORK, endpoints, minerCommand } = await import("../lib/site.ts");
  const rust = readFileSync(join(ROOT, "../../crates/swanomaly-primitives/src/address.rs"), "utf8");
  const prefix = NETWORK.addressPrefix.replace(/1$/, "");
  assert.ok(new RegExp(`chain_id. ${NETWORK.chainId}, prefix .${prefix}.`).test(rust), "chain id or address prefix differs from the chain's constants");
  assert.match(NETWORK.packageKey, /^[0-9a-f]{64}$/);
  const e = endpoints();
  const cmd = minerCommand();
  for (const v of [e.node, e.packages, NETWORK.packageKey, NETWORK.addressPrefix]) assert.ok(cmd.includes(v), `the miner command lacks ${v}`);
  assert.ok(!cmd.includes("--gpu") && minerCommand({ gpu: true }).endsWith("--gpu"));
  // PowerShell: one line, no backslash continuation, no "<".
  const windows = minerCommand({ gpu: true, windows: true });
  assert.ok(windows.startsWith(".\\swanomaly-miner.exe --node ") && windows.endsWith(" --gpu"), windows);
  assert.ok(!/[\n<>]| \\/.test(windows), `PowerShell cannot read this command: ${windows}`);
  assert.ok(windows.includes(`--release-key ${NETWORK.packageKey} --payout YOUR_SWNM1_ADDRESS`), windows);
  // No page repeats a network value by hand: the package key and the node host live in lib/site.ts only.
  for (const p of SITE_SOURCES.filter((x) => x !== "lib/site.ts" && !x.endsWith(".css") && !x.startsWith("app/legal/") && x !== "lib/legal-content.tsx"))
    assert.ok(!text(p).includes(NETWORK.packageKey) && !text(p).includes(NETWORK.nodeHost), `${p} hard-codes a network value`);
});

test("the recorded proofs are real recorded blocks, and the replay stages are ordered", async () => {
  const { RECORDED_PROOFS, RECORDED_TIP } = await import("../lib/recorded.ts");
  const { LAST_STAGE, STAGES, STAGE_MS, nextStage, prevStage, nodeProgress, stageState, truncate } = await import("../lib/proofs.ts");
  const fx = JSON.parse(readFileSync(join(ROOT, "../../tools/acceptance/fixtures.json"), "utf8")) as { responses: Record<string, string> };
  const blocks = JSON.parse(fx.responses["/v1/blocks?limit=100"]!) as Array<Record<string, string | number>>;
  assert.equal(RECORDED_PROOFS[0], RECORDED_TIP);
  for (const p of RECORDED_PROOFS.slice(1)) {
    const b = blocks.find((x) => x.height === p.height);
    assert.ok(b, `block ${p.height} is not in the recording`);
    assert.deepEqual([p.tableId, p.hash, p.nonce, p.traceDigest, p.rarityBits, p.difficultyBits], [b.table_id, b.hash, b.nonce, b.trace_digest, b.rarity_bits, b.difficulty_bits]);
  }
  for (const p of RECORDED_PROOFS) for (const v of [p.hash, p.nonce, p.traceDigest]) assert.match(v, /^[0-9a-f]{64}$/);
  assert.deepEqual(STAGES.map((s) => s.id), ["attempt", "nonce", "replay", "compare", "verified"]);
  assert.equal(STAGES.length - 1, LAST_STAGE);
  assert.equal(nextStage(LAST_STAGE), LAST_STAGE);
  assert.equal(prevStage(0), 0);
  assert.equal(STAGE_MS.length, STAGES.length);
  assert.deepEqual([0, 1, 2].map((n) => nodeProgress(n, 0)), [0, 0, 0]);
  assert.deepEqual([0, 1, 2].map((n) => nodeProgress(n, STAGE_MS[2]!)), [1, 1, 1]);
  assert.ok(nodeProgress(0, 600) > nodeProgress(2, 600), "the nodes finish one after the other");
  assert.deepEqual([stageState(0, 1), stageState(1, 1), stageState(2, 1)], ["done", "active", "todo"]);
  assert.equal(truncate("abcdefghijklmnopqrstuvwxyz", 4, 4), "abcd…wxyz");
});

test("the measured speeds are consistent", async () => {
  const { BENCH, speedup } = await import("../lib/bench.ts");
  assert.equal(speedup(1000, 5000), 5);
  assert.equal(speedup(1000, null), null);
  assert.ok(BENCH.every((r) => r.cpu > 0 && (r.gpu === null || r.gpu > 0)));
});

test("the site is closed to search engines unless the founder opens it", async () => {
  const { SEARCH_ENGINES_OPEN, indexingAllowed } = await import("../lib/site.ts");
  assert.equal(SEARCH_ENGINES_OPEN, false);
  assert.equal(indexingAllowed(), false);
});

// ---- Public replay (an internal working paper, ADR 0139 and 0140) -------------------------------------------------
test("the money split on the site is the one of ADR 0140, and no Discovery Pool exists", async () => {
  const ui = await import("@swanomaly/ui");
  assert.equal(ui.DEV_FUND_BPS, 1_000);
  assert.equal(ui.MINER_BPS, 9_000);
  assert.equal(ui.WINNER_BPS_OF_M, 3_000);
  assert.equal(ui.ROUND_POOL_BPS_OF_M, 7_000);
  assert.equal(ui.MAX_PAID_SHARES, 128);
  const [fund, miners] = [(ui.INITIAL_SUBSIDY_SWNM * ui.DEV_FUND_BPS) / 10_000, (ui.INITIAL_SUBSIDY_SWNM * ui.MINER_BPS) / 10_000];
  assert.equal(fund.toFixed(2), "1.00");
  assert.equal(((miners * ui.WINNER_BPS_OF_M) / 10_000).toFixed(2), "2.70");
  assert.equal(((miners * ui.ROUND_POOL_BPS_OF_M) / 10_000).toFixed(2), "6.30");
  assert.ok(!("DISCOVERY_POOL_BPS" in ui), "the Discovery Pool constant is gone");
});

test("public texts keep no committee, gateway, vault, sealed-result or discovery-pool statement", () => {
  // A plain denial ("no committee") is allowed; anything else with these words is a stale statement.
  const DENIALS = [
    /no committee,? gateway or vault/gi,
    /no committee (takes part|or other trusted party)/gi,
    /without trusting a committee/gi,
    /core without a committee/gi,
    /encrypted wallet vault/gi,
  ];
  const STALE = /committee|gateway|\bvault\b|attestation|\bdkg\b|sealing|sealed|secret seed|discovery pool|discovery bonus|envelope \(/i;
  for (const p of SITE_SOURCES.filter((x) => !x.endsWith(".css"))) {
    let src = text(p).replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "").replace(/className="[^"]*"|className=\{`[^`]*`\}/g, "").replace(/\s+/g, " ");
    for (const d of DENIALS) src = src.replace(d, "");
    const hit = STALE.exec(src);
    assert.ok(!hit, `${p}: stale wording "${hit?.[0]}" near "${src.slice(Math.max(0, (hit?.index ?? 0) - 40), (hit?.index ?? 0) + 60)}"`);
  }
});

test("the miner command on the site names no Gateway and no submission key", async () => {
  const { minerCommand } = await import("../lib/site.ts");
  assert.ok(/--payout/.test(minerCommand()) && !/--gateway|--submission-key/.test(minerCommand({ gpu: true })));
  for (const p of ["app/mine/page.tsx", "app/testnet/page.tsx"]) {
    // The testnet page no longer prints a miner command (the testnet is closed); the old Gateway options must still be absent from both.
    const src = text(p);
    assert.ok(!/--gateway|--submission-key|gatewayHost/.test(src), `${p}: an option of the old Gateway protocol`);
    if (p === "app/mine/page.tsx") assert.ok(/--payout|minerCommand\(/.test(src), `${p}: the miner command should name the payout address`);
  }
});

test("the FAQ answers the public-replay questions and the pool answer states the 10 % fee cap and the trust risk", () => {
  const faq = text("app/faq/page.tsx").replace(/\s+/g, " ");
  for (const q of ["Can I check a block myself?", "Who gets the money?", "Is the Development Fund permanent?", "What do I lose by publishing results?", "Can I run or join a pool?"])
    assert.ok(faq.includes(`q: "${q}"`), `FAQ lacks: ${q}`);
  assert.ok(faq.includes("caps its fee at 10 %") && faq.includes("Trusting a pool is a risk"));
});

test("the mainnet facts of the site are the ones of the node", async () => {
  const { MAINNET, LAUNCH_TABLES, DATA_CREDITS } = await import("../lib/site.ts");
  const rs = readFileSync(join(ROOT, "../../crates/swanomaly-primitives/src/address.rs"), "utf8");
  assert.ok(rs.includes(`MAINNET_COIN_TYPE: Option<u32> = Some(${String(MAINNET.coinType).replace(/(\d)(?=(\d{3})+$)/g, "$1_")})`));
  assert.ok(rs.includes(`Network::Mainnet => "${MAINNET.addressPrefix.replace(/1$/, "")}"`));
  assert.equal(MAINNET.windowBlocks, 720);
  // Every launch table explains itself in plain words, with a real-data source and a credit, and none of them carries a score.
  for (const t of LAUNCH_TABLES) {
    assert.ok((t.simulates ?? "").length > 40 && (t.source ?? "").length > 3 && (t.credit ?? "").length > 20, `${t.code}: simulates, source and credit are written`);
    assert.ok(!/\b(score|skill|AUC|brier)\b|\+0\.\d/i.test([t.simulates, t.source, t.credit].join(" ")), `${t.code}: no model score in a public text`);
  }
  assert.ok(DATA_CREDITS.length >= 3);
});

test("the network block is the mainnet's, and the site says the testnet and its linking are closed", async () => {
  const site = await import("../lib/site.ts");
  assert.equal(site.NETWORK.chainId, 1);
  assert.equal(site.NETWORK.addressPrefix, "swnm1");
  assert.equal(site.NETWORK.coin, "SWNM");
  assert.equal(site.NETWORK.packageKey, "4fa1afae038876e113e212edcf5e5432f70022f2bee503cb2996a00be0ecc5c1");
  assert.equal(site.MAINNET.addressPrefix, site.NETWORK.addressPrefix);
  assert.ok(site.minerCommand().includes("--payout <your swnm1 address>"));
  assert.ok(!/tswnm|tSWNM/.test(site.minerCommand()), "the miner command names no testnet value");
  // The frozen ledger and the deadline are stated once, in lib/site.ts, and the testnet page reads them there.
  assert.equal(site.TESTNET_FINAL.block, 6_138);
  assert.equal(site.TESTNET_FINAL.addresses, 41);
  assert.match(site.TESTNET_FINAL.merkleRoot, /^[0-9a-f]{64}$/);
  assert.equal(site.LINK_DEADLINE, "25 December 2026, 23:59 UTC");
  const page = text("app/testnet/page.tsx").replace(/\s+/g, " ");
  assert.ok(page.includes('id="link" title="Linking is closed"') && page.includes("swanomaly-link verify claim.json"));
  assert.ok(page.includes("Never post your 24 words"));
  assert.ok(!/swanomaly-link sign/.test(page), "no instruction to sign a claim that can no longer be added");
  assert.ok(page.includes("20 tSWNM earned = 1 SWNM") && page.includes("131,400 blocks") && page.includes("at least 6 of the 9 periods"));
  const layout = text("app/layout.tsx").replace(/\s+/g, " ");
  // Until the mainnet works, the notice is the launch banner: the founder's words, held in one place for the three web applications.
  const { MAINNET_BANNER } = await import("@swanomaly/ui/phase");
  assert.ok(layout.includes("<MainnetBanner initial={mainnet}"));
  assert.ok(MAINNET_BANNER.linking.join(" ").includes("The public testnet has successfully concluded"));
  assert.ok(MAINNET_BANNER.closed.join(" ").includes("Address linking is now closed."));
  assert.ok(!/Start in four steps|Public testnet running/.test(text("app/testnet/page.tsx") + text("app/roadmap/page.tsx")));
});

test("linking stays closed: no page invites to link an address, and none says that the mainnet is still to come", async () => {
  const site = await import("../lib/site.ts");
  assert.equal(new Date(site.LINK_DEADLINE_AT).toISOString(), "2026-12-26T00:00:00.000Z");
  assert.ok(!("linkingOpen" in site) && !("MAINNET_LIVE" in site));
  for (const p of SITE_SOURCES.filter((x) => x.endsWith(".tsx") && x !== "lib/legal-content.tsx" && !x.startsWith("app/legal/"))) {
    const src = text(p).replace(/\s+/g, " ");
    assert.ok(!/link your (testnet )?address|How to link|before the deadline to receive your/i.test(src), `${p}: an invitation to link`);
    assert.ok(!/mainnet (has not started|is not live|waits for)|when the mainnet (starts|opens|launches)|no date on this site/i.test(src), `${p}: the mainnet runs since 27 December 2026`);
  }
});

test("the simulations in the draw: a retired table is never shown as mined, and no page counts them by hand", async () => {
  const site = await import("../lib/site.ts");
  assert.deepEqual(site.LAUNCH_TABLES.filter((t) => t.retired).map((t) => t.code), ["ATM-03"]);
  assert.deepEqual(site.MINED_TABLES.map((t) => t.code), ["ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"]);
  assert.equal(site.MINED, "six");
  for (const p of SITE_SOURCES.filter((x) => x.endsWith(".tsx") && x !== "lib/legal-content.tsx" && !x.startsWith("app/legal/")))
    assert.ok(!/\b(seven|eight) (launch |mined |simulation )?(tables|simulations|models|training tasks)|benchmark --table 1003/i.test(text(p)), `${p}: an old count of the tables`);
});

test("the winning rule of the site is the open lottery: no page says that the rarest event wins", () => {
  for (const p of SITE_SOURCES.filter((x) => x.endsWith(".tsx") && x !== "lib/legal-content.tsx" && !x.startsWith("app/legal/")))
    assert.ok(!/rarest (event|run|scenario) wins|rarer than the difficulty|event is rare enough/i.test(text(p)), `${p}: the rule of before block 300`);
});

test("the sponsorship wording of the simulations page is the one of the enterprise page and ADR 0171", () => {
  const page = text("app/domains/page.tsx");
  assert.ok(!/Sponsored weight is closed/.test(page));
  assert.ok(page.includes("at most 5 % of the draw to one table, and 40 % in total"));
  assert.ok(text("app/enterprise/page.tsx").includes("capped at 5 % of the draw, and all sponsorships together at 40 %"));
});

test("server reads of the website carry the visitor's address", () => {
  const api = text("lib/api.ts");
  assert.ok(api.includes("forwardedFor(await headers())") && api.includes("createClient({ baseUrl, fetch: serverFetch })"));
});

test("the pages close linking at the same instant as the launch banner", async () => {
  const { LINK_DEADLINE_AT } = await import("../lib/site.ts");
  const { LINK_CLOSE_AT } = await import("@swanomaly/ui/phase");
  assert.equal(LINK_DEADLINE_AT, LINK_CLOSE_AT);
});
