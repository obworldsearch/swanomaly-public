// @swanomaly/i18n: the ICU subset, negotiation, fallbacks and catalog checks (ADR 0068).
import assert from "node:assert/strict";
import { test } from "node:test";

import { LOCALES, MessageSyntaxError, argumentNames, createTranslator, en, format, negotiate, parse, t } from "../src/index.ts";

test("arguments, numbers, plurals with exact cases and #, selects, quotes", () => {
  assert.equal(format("Hello {name}", { name: "Ada" }), "Hello Ada");
  assert.equal(format("{n, number} attempts", { n: 1234567 }), "1,234,567 attempts");
  assert.equal(format("{n, number}", { n: 12_345_678_901_234_567_890n }), "12,345,678,901,234,567,890");
  const p = "{count, plural, =0 {none} one {# block} other {# blocks}}";
  assert.equal(format(p, { count: 0 }), "none");
  assert.equal(format(p, { count: 1 }), "1 block");
  assert.equal(format(p, { count: 1500 }), "1,500 blocks");
  assert.equal(format("{n, plural, offset:1 one {you and # other} other {you and # others}}", { n: 3 }), "you and 2 others");
  const s = "{kind, select, block {Block reward} share {Share payout} other {Other}}";
  assert.equal(format(s, { kind: "share" }), "Share payout");
  assert.equal(format(s, { kind: "x" }), "Other");
  assert.equal(format("'{literal}' and ''quotes'' and it's"), "{literal} and 'quotes' and it's");
  assert.equal(format("{n, plural, other {'#' is # }}", { n: 2 }), "# is 2 ");
});

test("malformed messages and missing arguments are errors", () => {
  for (const bad of ["{", "a }", "{n, plural, one {x}}", "{n, rocket}", "{n, select, a {x} a {y} other {z}}", "'{"]) {
    assert.throws(() => parse(bad), MessageSyntaxError, bad);
  }
  assert.throws(() => format("{x}"), /missing argument 'x'/);
  assert.throws(() => format("{x, number}", { x: "abc" }), /must be a number/);
});

test("negotiation picks a shipped locale, English otherwise", () => {
  assert.deepEqual([...LOCALES], ["en"]);
  assert.equal(negotiate("fr-FR,fr;q=0.9,en-GB;q=0.8"), "en");
  assert.equal(negotiate(["de", "en-US"]), "en");
  assert.equal(negotiate(null), "en");
  assert.equal(negotiate("*;q=0"), "en");
});

test("the translator formats, falls back and reports once", () => {
  assert.equal(t("common.blocks", { count: 2 }), "2 blocks");
  const errors: Error[] = [];
  const tr = createTranslator("en", (e) => errors.push(e));
  assert.equal(tr("common.supportCode"), en["common.supportCode"], "missing argument: raw text, no crash");
  tr("common.supportCode");
  assert.equal(errors.length, 1);
});

test("every catalog message parses and every shipped catalog has the English ids and arguments", () => {
  for (const [key, message] of Object.entries(en)) {
    assert.doesNotThrow(() => parse(message), key);
    assert.match(key, /^[a-z]+(\.[A-Za-z0-9]+)+$/, `id ${key}`);
    assert.doesNotMatch(message, /\s$|^\s/, `${key} has no stray spaces`);
  }
  // Only English ships (hard rule 7); a future catalog must match ids and argument names.
  const catalogs: Record<string, Record<string, string>> = { en };
  for (const [locale, catalog] of Object.entries(catalogs)) {
    assert.deepEqual(Object.keys(catalog).sort(), Object.keys(en).sort(), locale);
    for (const key of Object.keys(en)) {
      assert.deepEqual(argumentNames(catalog[key]!), argumentNames(en[key as keyof typeof en]), `${locale} ${key}`);
    }
  }
});
