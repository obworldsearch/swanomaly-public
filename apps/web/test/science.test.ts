// The Science page is hidden unless the founder signed off the exact text shown (ADR 0107).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { fingerprint, isSciencePath, label, loadScience, visible } from "../lib/science.ts";

const placeholder = JSON.parse(
  readFileSync(new URL("../../../tools/acceptance/science-placeholder.json", import.meta.url), "utf8"),
);
const copy = () => structuredClone(placeholder);
const signed = (file: typeof placeholder) => ({
  ...file,
  sign_off: { ...file.sign_off, sha256: fingerprint(file.showcase) },
});

test("hidden by default: no file, no sign-off, or a text changed after the sign-off", () => {
  assert.equal(loadScience(undefined), null);
  assert.equal(loadScience(""), null);
  assert.equal(loadScience("/no/such/file.json"), null);
  assert.equal(visible({ ...copy(), sign_off: null }), null);
  const changed = copy();
  changed.showcase.summary += " ";
  assert.equal(visible(changed), null);
});

test("every spelling of the page's address is recognised", () => {
  for (const path of ["/science", "/science/", "/%73cience", "/scienc%65"]) assert.ok(isSciencePath(path), path);
  for (const path of ["/", "/sciences", "/about", "/docs/science", "/%zz"]) assert.ok(!isSciencePath(path), path);
});

test("the placeholder used for the screenshots is shown, as a candidate", () => {
  const shown = visible(copy())!;
  assert.match(shown.showcase!.title, /placeholder/i);
  assert.equal(label(shown.showcase!), "Candidate, not confirmed");
  assert.equal(visible(signed({ ...copy(), showcase: null }))!.showcase, null);
});

test("confirmed only when all four criteria pass", () => {
  const file = copy();
  for (const k of ["plausible", "novel", "reproduced"]) file.showcase.criteria[k].passed = true;
  assert.equal(label(visible(signed(file))!.showcase!), "Candidate, not confirmed");
  file.showcase.criteria.expert.passed = true;
  assert.equal(label(visible(signed(file))!.showcase!), "Confirmed");
});

test("a field outside the list, a second candidate, bulk data or no case against: refused, even signed", () => {
  const refused = (change: (f: ReturnType<typeof copy>) => void) => {
    const file = copy();
    change(file);
    assert.equal(visible(signed(file)), null);
  };
  refused((f) => (f.showcase.calibration = [1, 2, 3]));
  refused((f) => (f.showcase.charts[0].series.parameters = { dt: 1 }));
  refused((f) => (f.showcase = [f.showcase, f.showcase]));
  refused((f) => (f.showcase.charts[0].series.points = Array.from({ length: 61 }, (_, i) => ({ x: i, y: i }))));
  refused((f) => (f.showcase.against = []));
  refused((f) => (f.showcase.criteria.extra = { passed: true, basis: "x" }));
});
