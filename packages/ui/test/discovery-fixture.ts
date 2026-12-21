// TEST DATA ONLY. A ledger of one invented entry, marked FIXTURE in every text, and signed with throw-away keys made on the spot.
// It exists for the tests and for the screenshots of the detail page. It is not a finding, nothing in the product imports it, and a
// production deployment refuses it twice: the keys are not the founder's, and an entry titled FIXTURE is refused unless the
// environment variable SWANOMALY_DISCOVERY_ALLOW_FIXTURE=1 is set (never set in production).
import { generateKeyPairSync } from "node:crypto";

import { FIXTURE_MARK, type Ledger, type LedgerFile } from "../src/discovery/ledger.ts";
import { digestOf, signLine } from "../src/discovery/verify.ts";

const F = FIXTURE_MARK;

export function fixtureLedger(entries = 1): Ledger {
  const entry = (n: number) => ({
    number: n,
    title: `${F}: a test entry, not a finding (${n})`,
    summary: `${F}, not a finding. This text exists to test the layout of a confirmed discovery's record: a long enough summary to wrap over several lines on a phone and to show how the card clamps it, with nothing in it that is true of the world.`,
    confirmed_on: "2030-01-15",
    table: { code: "SWX-01", id: 9001, version: 1 },
    block: { height: 1234 + n, hash: `${n}f`.padEnd(64, "a").slice(0, 64) },
    estimator: {
      method: `${F} estimator: a method that ignores which attempts won, with a stated interval.`,
      quantity: `${F} rate of the test event`,
      unit: "times the baseline rate",
      estimate: 3.1,
      low: 2.2,
      high: 4.4,
      level: "95 percent",
      baseline: 1,
      baseline_name: `${F} null baseline`,
    },
    proofs: {
      plausible: {
        signed_tdd: `${F} TDD, version 1, signature record 1`,
        known_cases: { result: "passed" as const, record: `${F} known-cases run record` },
        real_data_check: { result: "passed" as const, record: `${F} real-data check record` },
        model_limits: { result: "passed" as const, record: `${F} model-limits record` },
      },
      novel: {
        searched: [
          { source: `${F} catalogue A`, version_or_doi: "test-1", licence: "test licence", query: `${F} query A`, date: "2030-01-02", found_prior_record: false as const, result: `${F}: nothing found.` },
          { source: `${F} publications B`, version_or_doi: "test-2", licence: "test licence", query: `${F} query B`, date: "2030-01-03", found_prior_record: false as const, result: `${F}: nothing found.` },
        ],
      },
      reproduced: {
        bit_exact: { result: "passed" as const, record: `${F} bit-exact regeneration record` },
        second_implementation: { name: `${F} second implementation, revision 1`, shares_no_stepping_code: true as const, time_step: `${F}: half the reference step`, same_event_class: true as const, record: `${F} second-run record` },
      },
      expert: {
        name: `${F} Expert (not a person)`,
        competence: `${F}: stated competence in the table's field`,
        outside_project: true as const,
        agreement: `${F} agreement 1`,
        date: "2030-01-10",
        statement_kept: `${F} statement, kept offline`,
        statement_sha256: "c".repeat(64),
        confirms: true as const,
      },
    },
    real_data_test: { dataset: `${F} dataset (invented)`, written_before: true as const, rule: `${F}: a pass line written before the test.`, result: `${F}: passed.`, record: `${F} test record`, passed: true as const },
    limits: [`${F}: it says nothing about the real world.`, `${F}: it holds only inside the test model.`],
    not_checked: [`${F}: nothing here was checked, it is invented.`],
  });
  return { version: 1, network: "mainnet", issued: "2030-01-16", entries: Array.from({ length: entries }, (_, i) => entry(i + 1)) };
}

/** A fresh pair of throw-away keys: the secret seed and the public key, both hex. */
export function throwawayKey(): { secret: string; key: string } {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  return {
    secret: privateKey.export({ format: "der", type: "pkcs8" }).subarray(-32).toString("hex"),
    key: publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("hex"),
  };
}

export function signedFixture(ledger: Ledger = fixtureLedger(), keys = [throwawayKey(), throwawayKey()]) {
  const digest = digestOf(ledger);
  const file: LedgerFile = { ledger, signatures: keys.map((k) => signLine(k.secret, digest)) };
  return { file, keys, founderKeys: keys.map((k) => k.key), raw: JSON.stringify(file) };
}
