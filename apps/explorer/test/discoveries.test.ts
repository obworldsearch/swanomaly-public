// The explorer's discovery pages: what is read, what is refused, and that the test fixture can never reach a production route.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { entryNumber } from "@swanomaly/ui/discovery/ledger";
import { loadLedgerFromEnv } from "@swanomaly/ui/discovery/verify";

import { fixtureLedger, signedFixture } from "../../../packages/ui/test/discovery-fixture.ts";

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
test("a record address takes a plain positive number and nothing else", () => {
  assert.equal(entryNumber("1"), 1);
  assert.equal(entryNumber("42"), 42);
  for (const bad of ["0", "01", "-1", "1.5", "1e3", " 1", "1 ", "ledger.json", "", "99999999", "%31", "١"]) assert.equal(entryNumber(bad), null, bad);
});

const write = (raw: string) => {
  const path = join(mkdtempSync(join(tmpdir(), "ex-ledger-")), "ledger.json");
  writeFileSync(path, raw);
  return path;
};

test("the page reads the signed file the deployment names, and the raw bytes are what the file route serves", () => {
  const { raw, founderKeys } = signedFixture();
  const env = { SWANOMALY_DISCOVERY_LEDGER: write(raw), SWANOMALY_DISCOVERY_FOUNDER_KEYS: founderKeys.join(" "), SWANOMALY_DISCOVERY_ALLOW_FIXTURE: "1" };
  const v = loadLedgerFromEnv(env)!;
  assert.equal(v.raw, raw);
  assert.equal(v.ledger.entries[0]!.number, 1);
});

test("a production deployment shows nothing from the fixture: no switch, no keys, or the wrong keys", () => {
  const { raw, founderKeys } = signedFixture();
  const path = write(raw);
  const keys = founderKeys.join(",");
  assert.equal(quiet(() => loadLedgerFromEnv({ SWANOMALY_DISCOVERY_LEDGER: path, SWANOMALY_DISCOVERY_FOUNDER_KEYS: keys })), null, "no switch");
  assert.equal(loadLedgerFromEnv({ SWANOMALY_DISCOVERY_LEDGER: path, SWANOMALY_DISCOVERY_ALLOW_FIXTURE: "1" }), null, "no keys");
  const other = signedFixture();
  assert.equal(quiet(() => loadLedgerFromEnv({ SWANOMALY_DISCOVERY_LEDGER: path, SWANOMALY_DISCOVERY_FOUNDER_KEYS: other.founderKeys.join(","), SWANOMALY_DISCOVERY_ALLOW_FIXTURE: "1" })), null, "other keys");
  assert.equal(loadLedgerFromEnv({}), null, "nothing configured: the pages show the empty state");
});

test("an empty signed ledger shows as signed and empty, not as a fixture", () => {
  const { raw, founderKeys } = signedFixture(fixtureLedger(0));
  const v = loadLedgerFromEnv({ SWANOMALY_DISCOVERY_LEDGER: write(raw), SWANOMALY_DISCOVERY_FOUNDER_KEYS: founderKeys.join(",") })!;
  assert.deepEqual([v.ledger.entries.length, v.fixture], [0, false]);
});

const files = (dir: string): string[] =>
  readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    return statSync(p).isDirectory() ? (f === "node_modules" || f === ".next" || f === "test" ? [] : files(p)) : [p];
  });

test("no code of the app imports the fixture, and the discovery files hold no banned word", () => {
  const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
  const own = files(root).filter((f) => /\.(tsx?|css)$/.test(f));
  assert.ok(own.length > 20);
  for (const f of own) {
    const text = readFileSync(f, "utf8");
    assert.doesNotMatch(text, /discovery-fixture|fixtureLedger|signedFixture|throwawayKey/, `${f} reaches the fixture`);
  }
  for (const f of own.filter((x) => /discover|disc-/.test(x.replaceAll("\\", "/")))) {
    const text = readFileSync(f, "utf8");
    assert.doesNotMatch(text, new RegExp(BANNED + "|calibrat|provisional curves|10\\^8|\\bn" + "eb\\b", "i"), f);
  }
});
