// The discovery experience: the ledger's schema, the founder-signature check, the illustrations' logic, and the public wording.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { BIAS, CAVEAT, CRITERIA, NEVER, RUNGS, SIGNATURE_STEP, STAGES } from "../src/discovery/content.ts";
import { FIXTURE_MARK, SIGN_TAG, canonical, parseLedger, signedText, splitSignature } from "../src/discovery/ledger.ts";
import { averages, draw, verdict } from "../src/discovery/logic.ts";
import { digestOf, loadLedger, loadLedgerFromEnv, parseKeys, signLine, verifyLedgerFile } from "../src/discovery/verify.ts";
import { fixtureLedger, signedFixture, throwawayKey } from "./discovery-fixture.ts";

const opts = (founderKeys: string[], extra: object = {}) => ({ network: "mainnet", founderKeys, allowFixture: true, ...extra });
const verify = (file: unknown, founderKeys: string[], extra: object = {}) => verifyLedgerFile(file, JSON.stringify(file), opts(founderKeys, extra));
const quiet = <T>(f: () => T): T => {
  const warn = console.warn;
  console.warn = () => {};
  try {
    return f();
  } finally {
    console.warn = warn;
  }
};

// The names that must never appear are assembled from pieces so that this file does not spell them.
const BANNED = ["au" + "rion", "cla" + "ude", "anthro" + "pic", "reflet" + "-digital", "law" + "yer", "jur" + "iste", "legal" + " pack"].join("|");
test("the fixture is a valid, signed ledger, and it says so everywhere", () => {
  const { file, founderKeys } = signedFixture();
  const v = verify(file, founderKeys)!;
  assert.equal(v.ledger.entries.length, 1);
  assert.equal(v.signers.length, 2);
  assert.equal(v.fixture, true);
  assert.equal(v.digest, digestOf(v.ledger).toString("hex"));
  const e = v.ledger.entries[0]!;
  assert.ok(e.title.startsWith(FIXTURE_MARK) && e.summary.startsWith(FIXTURE_MARK) && e.proofs.expert.name.includes(FIXTURE_MARK));
});

test("production refuses a test entry even when it is validly signed", () => {
  const { file, founderKeys } = signedFixture();
  assert.equal(quiet(() => verify(file, founderKeys, { allowFixture: false })), null);
});

test("an empty ledger is valid, signed, and not a fixture", () => {
  const { file, founderKeys } = signedFixture(fixtureLedger(0));
  const v = verify(file, founderKeys, { allowFixture: false })!;
  assert.deepEqual([v.ledger.entries.length, v.fixture], [0, false]);
});

test("changing one character after the signatures hides the ledger", () => {
  const { file, founderKeys } = signedFixture();
  const changed = structuredClone(file);
  changed.ledger.entries[0]!.summary += " ";
  assert.equal(quiet(() => verify(changed, founderKeys)), null);
  const other = structuredClone(file);
  other.ledger.entries[0]!.estimator.high = 4.5;
  assert.equal(quiet(() => verify(other, founderKeys)), null);
});

test("two distinct founder keys are needed, every signature must be good, and an outsider's key does not count", () => {
  const ledger = fixtureLedger();
  const [a, b, c] = [throwawayKey(), throwawayKey(), throwawayKey()] as const;
  const d = digestOf(ledger);
  const founders = [a.key, b.key];
  const make = (...lines: string[]) => ({ ledger, signatures: lines });
  assert.ok(verify(make(signLine(a.secret, d), signLine(b.secret, d)), founders));
  assert.equal(quiet(() => verify(make(signLine(a.secret, d)), founders)), null, "one signature");
  assert.equal(quiet(() => verify(make(signLine(a.secret, d), signLine(a.secret, d)), founders)), null, "the same key twice");
  assert.equal(quiet(() => verify(make(signLine(a.secret, d), signLine(c.secret, d)), founders)), null, "a key that is not the founder's");
  const wrong = signLine(b.secret, digestOf(fixtureLedger(2)));
  assert.equal(quiet(() => verify(make(signLine(a.secret, d), wrong), founders)), null, "a signature over other text");
  assert.equal(quiet(() => verify(make(signLine(a.secret, d), "not a signature"), founders)), null);
  assert.equal(quiet(() => verify(make(signLine(a.secret, d), signLine(b.secret, d), signLine(c.secret, d)), founders)), null, "an extra outsider signature");
});

test("a ledger of another network, or an unknown field anywhere, is refused even when signed", () => {
  const refused = (change: (l: ReturnType<typeof fixtureLedger>) => void) => {
    const l = fixtureLedger();
    change(l);
    const { file, founderKeys } = signedFixture(l);
    assert.equal(quiet(() => verify(file, founderKeys)), null);
  };
  refused((l) => (l.network = "testnet"));
  refused((l) => ((l as unknown as Record<string, unknown>).note = "x"));
  refused((l) => ((l.entries[0] as unknown as Record<string, unknown>).seed = "0"));
  refused((l) => ((l.entries[0]!.estimator as unknown as Record<string, unknown>).parameters = [1]));
  refused((l) => ((l.entries[0]!.proofs.plausible as unknown as Record<string, unknown>).extra = 1));
});

test("an entry that is not confirmed cannot be listed", () => {
  const refused = (change: (e: ReturnType<typeof fixtureLedger>["entries"][number]) => void) => {
    const l = fixtureLedger();
    change(l.entries[0]!);
    const { file, founderKeys } = signedFixture(l);
    assert.equal(quiet(() => verify(file, founderKeys)), null);
  };
  refused((e) => ((e.proofs.plausible.real_data_check as { result: string }).result = "not-run"));
  refused((e) => ((e.proofs.novel.searched[0] as { found_prior_record: boolean }).found_prior_record = true));
  refused((e) => (e.proofs.novel.searched = []));
  refused((e) => ((e.proofs.expert as { outside_project: boolean }).outside_project = false));
  refused((e) => ((e.proofs.expert as { confirms: boolean }).confirms = false));
  refused((e) => ((e.proofs.reproduced.second_implementation as { shares_no_stepping_code: boolean }).shares_no_stepping_code = false));
  refused((e) => ((e.real_data_test as { passed: boolean }).passed = false));
  refused((e) => (e.proofs.expert.date = "2030-02-01"));
  refused((e) => (e.proofs.novel.searched[0]!.date = "2030-03-01"));
  refused((e) => (e.limits = []));
  refused((e) => (e.not_checked = []));
  refused((e) => (e.estimator.estimate = 9));
  refused((e) => (e.block.hash = "zz"));
  refused((e) => (e.confirmed_on = "2030-02-30"));
  refused((e) => (e.summary = " "));
  refused((e) => (e.summary = "x".repeat(1_201)));
  refused((e) => (e.number = 2));
});

test("entries run 1, 2, 3 without gaps", () => {
  const l = fixtureLedger(3);
  assert.equal(parseLedger(structuredClone(l), { network: "mainnet", allowFixture: true }).entries.length, 3);
  l.entries.splice(1, 1);
  assert.throws(() => parseLedger(l, { network: "mainnet", allowFixture: true }));
});

test("the signed text is the tag and the canonical ledger, whatever the key order", () => {
  const l = fixtureLedger();
  const flip = (v: unknown): unknown =>
    Array.isArray(v) ? v.map(flip) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).reverse().map(([k, x]) => [k, flip(x)])) : v;
  const shuffled = flip(l);
  assert.equal(signedText(l), signedText(shuffled));
  assert.ok(signedText(l).startsWith(`${SIGN_TAG}\n{"entries":`));
  assert.equal(canonical({ b: [2, { d: 1, c: 0 }], a: "x" }), '{"a":"x","b":[2,{"c":0,"d":1}]}');
  assert.deepEqual(splitSignature(`${"a".repeat(64)}:${"b".repeat(128)}`), { key: "a".repeat(64), signature: "b".repeat(128) });
  assert.equal(splitSignature("nope"), null);
  assert.equal(splitSignature(`${"A".repeat(64)}:${"b".repeat(128)}`), null);
});

test("founder keys are read from a list, others ignored", () => {
  const a = "a".repeat(64);
  const b = "b".repeat(64);
  assert.deepEqual(parseKeys(`${a}, ${b.toUpperCase()}  ${a} short`), [a, b]);
  assert.deepEqual(parseKeys(undefined), []);
});

test("the file on disk: read from the environment, refused when it is missing, too big, or the keys are not named", () => {
  const dir = mkdtempSync(join(tmpdir(), "ledger-"));
  const { raw, founderKeys } = signedFixture();
  const path = join(dir, "ledger.json");
  writeFileSync(path, raw);
  const env = (extra: Record<string, string>) => ({ SWANOMALY_DISCOVERY_LEDGER: path, SWANOMALY_DISCOVERY_FOUNDER_KEYS: founderKeys.join(","), SWANOMALY_DISCOVERY_ALLOW_FIXTURE: "1", ...extra });
  const shown = loadLedgerFromEnv(env({}))!;
  assert.equal(shown.raw, raw);
  assert.equal(quiet(() => loadLedgerFromEnv(env({ SWANOMALY_DISCOVERY_ALLOW_FIXTURE: "0" }))), null, "a fixture is never shown without the switch");
  assert.equal(loadLedgerFromEnv({}), null);
  assert.equal(loadLedgerFromEnv(env({ SWANOMALY_DISCOVERY_FOUNDER_KEYS: founderKeys[0]! })), null, "fewer than two founder keys named");
  assert.equal(quiet(() => loadLedgerFromEnv(env({ SWANOMALY_DISCOVERY_FOUNDER_KEYS: `${throwawayKey().key},${throwawayKey().key}` }))), null);
  assert.equal(quiet(() => loadLedgerFromEnv(env({ SWANOMALY_DISCOVERY_NETWORK: "testnet" }))), null);
  assert.equal(quiet(() => loadLedger({ network: "mainnet", founderKeys, allowFixture: true }, join(dir, "missing.json"))), null);
  const big = join(dir, "big.json");
  writeFileSync(big, " ".repeat(400_001));
  assert.equal(quiet(() => loadLedger({ network: "mainnet", founderKeys, allowFixture: true }, big)), null);
  const bad = join(dir, "bad.json");
  writeFileSync(bad, "{");
  assert.equal(quiet(() => loadLedger({ network: "mainnet", founderKeys, allowFixture: true }, bad)), null);
});

test("a refusal names the place and never the content", () => {
  const l = fixtureLedger();
  l.entries[0]!.summary = "SECRET-SUMMARY-TEXT ".repeat(80);
  const { file, founderKeys } = signedFixture(l);
  const lines: string[] = [];
  const warn = console.warn;
  console.warn = (m: string) => lines.push(String(m));
  try {
    assert.equal(verify(file, founderKeys), null);
  } finally {
    console.warn = warn;
  }
  assert.ok(lines.length === 1 && !lines[0]!.includes("SECRET"), lines.join());
});

test("a candidate becomes a discovery only with four proofs and the signature", () => {
  assert.equal(verdict([true, true, true, false], true).tone, "candidate");
  assert.equal(verdict([true, true, true, true], false).tone, "ready");
  assert.equal(verdict([true, true, true, true], false).title, "Still a candidate");
  assert.equal(verdict([true, true, true, true], true).tone, "confirmed");
  assert.equal(verdict([false, false, false, false], true).tone, "candidate", "a signature without proofs counts for nothing");
});

test("selection bias: whatever is drawn, the winners average above everyone, and the draw is repeatable", () => {
  for (let seed = 1; seed <= 60; seed++) {
    const values = draw(seed).map((d) => d.v);
    for (const keep of [0.02, 0.1, 0.25, 0.5]) {
      const a = averages(values, keep);
      assert.ok(a.winners > a.all, `${seed} ${keep}`);
      assert.ok(a.cut <= a.winners);
    }
  }
  assert.deepEqual(draw(7), draw(7));
  assert.notDeepEqual(draw(7), draw(8));
  assert.equal(draw(3, 50).length, 50);
  assert.ok(draw(9).every((d) => d.lane >= 0 && d.lane <= 1 && Number.isFinite(d.v)));
});

test("the content follows ADR 0100: four proofs a to d, the signature, seven stages, three kinds", () => {
  assert.deepEqual(CRITERIA.map((c) => c.letter), ["a", "b", "c", "d"]);
  assert.deepEqual(CRITERIA.map((c) => c.key), ["plausible", "novel", "reproduced", "expert"]);
  assert.equal(STAGES.length, 7);
  assert.deepEqual(STAGES.map((s) => s.key), ["intake", "triage", "measure", "hypothesis", "real", "rerun", "confirm"]);
  assert.deepEqual(RUNGS.map((r) => r.key), ["score", "candidate", "discovery"]);
  assert.ok(CRITERIA[1]!.never.includes("never \u201cunknown to science\u201d"));
  assert.ok(CRITERIA[0]!.needs.some((n) => n.includes("candidates")), "a table without a passed real-data check yields candidates only");
  assert.ok(CRITERIA[3]!.never.includes("Neither the founder"));
});

const everyString = (v: unknown): string[] => (typeof v === "string" ? [v] : Array.isArray(v) ? v.flatMap(everyString) : v && typeof v === "object" ? Object.values(v).flatMap(everyString) : []);

test("the public wording: no banned word, no date, no promise, and a score or a candidate is never called a discovery", () => {
  const all = everyString([CRITERIA, SIGNATURE_STEP, RUNGS, STAGES, BIAS, NEVER, CAVEAT]).join("\n");
  for (const re of [new RegExp(BANNED + "|reflet|calibrat|provisional|10\\^8|\\bn" + "eb\\b|\\bau" + "rb\\b", "i"), /\d{4}-\d{2}-\d{2}|\b(19|20)\d{2}\b/, /coming soon|will be found|price|yield|profit|\bengine\b/i]) {
    assert.equal(re.exec(all)?.[0], undefined, `${re} matched`);
  }
  for (const r of RUNGS.filter((x) => x.key !== "discovery")) {
    assert.doesNotMatch(`${r.name} ${r.tagline} ${r.body}`, /discover/i, r.key);
  }
});

test("the source files hold no banned word either", () => {
  const dir = new URL("../src/discovery/", import.meta.url);
  for (const f of readdirSync(dir)) {
    const text = readFileSync(new URL(f, dir), "utf8");
    assert.doesNotMatch(text, new RegExp(BANNED + "|calibrat|provisional curves|10\\^8|\\bn" + "eb\\b", "i"), f);
  }
});
