import assert from "node:assert/strict";
import { test } from "node:test";

import { INSIGHT_LABEL, NAV, STUDY_STEPS, date, money, prob, share, stateName, swnm } from "../lib/format.ts";

test("the navigation covers every portal screen of section 17.5", () => {
  const labels = NAV.map((n) => n.label);
  for (const screen of ["Home", "Catalog", "Campaigns", "Studies", "Reports", "Datasets", "Brain insights", "Alerts", "API", "Team", "Billing", "Audit log", "Support"]) {
    assert.ok(labels.includes(screen), screen);
  }
  assert.deepEqual(
    STUDY_STEPS.map(([, l]) => l),
    ["Intake", "Security review", "SRB review", "Build", "Runs", "Results"],
  );
});

test("values are formatted in English with the insight label", () => {
  assert.equal(INSIGHT_LABEL, "Simulation-based insight. Not a real-world forecast.");
  assert.equal(prob(0.00012), "1.20e-4");
  assert.equal(prob(0.25), "0.2500");
  assert.equal(money(1801200, "EUR"), "18,012.00 EUR");
  assert.equal(swnm(150_000_000), "1.5 SWNM");
  assert.equal(share(50, 200), "25%");
  assert.equal(stateName("srb_review"), "SRB review");
  assert.equal(date(0), "1970-01-01 00:00 UTC");
});
