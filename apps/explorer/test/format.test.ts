import assert from "node:assert/strict";
import { test } from "node:test";

import { classify } from "../lib/format.ts";

test("search names heights, hashes, addresses and table codes", () => {
  assert.deepEqual(classify(" 983 "), { kind: "height", value: 983 });
  assert.deepEqual(classify("AB".repeat(32)), { kind: "hash", value: "ab".repeat(32) });
  assert.deepEqual(classify("dswnm1qp7eh8vdtz9qqgcfl4x0zs6y0le9pfxquvznjh5j"), {
    kind: "address",
    value: "dswnm1qp7eh8vdtz9qqgcfl4x0zs6y0le9pfxquvznjh5j",
  });
  // A hybrid (version 0x01, ADR 0134) address: from the shared Rust and TypeScript wallet vector.
  assert.deepEqual(classify("dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh"), {
    kind: "address",
    value: "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh",
  });
  assert.deepEqual(classify("atm-11"), { kind: "table", value: "ATM-11" });
  assert.deepEqual(classify("ATM5"), { kind: "table", value: "ATM-05" });
  assert.deepEqual(classify("<script>"), { kind: "unknown" });
});

test("the protection line names a plain key, a hybrid key and a multisig", async () => {
  const { protection } = await import("../lib/format.ts");
  assert.equal(protection({ multisig: false }), "Single Ed25519 key");
  assert.match(protection({ multisig: true, policy: { needed: 1, keys: [{ scheme: "hybrid" }] } }), /^Hybrid key/);
  assert.equal(
    protection({ multisig: true, policy: { needed: 2, keys: [{ scheme: "ed25519" }, { scheme: "hybrid" }, { scheme: "ed25519" }] } }),
    "Multisig: 2 of 3 keys, 1 hybrid",
  );
  assert.equal(protection({ multisig: true }), "Multisig account");
});

test("a hybrid address (version 0x01) is shown as hybrid before it has a policy; a classical one is not", async () => {
  const { addressVersion, protection } = await import("../lib/format.ts");
  const hybrid = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";
  const classical = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";
  assert.equal(addressVersion(hybrid), 1);
  assert.equal(addressVersion(classical), 0);
  assert.equal(addressVersion("nonsense"), null);
  assert.match(protection({ address: hybrid, multisig: false }), /^Hybrid address/);
  assert.equal(protection({ address: classical, multisig: false }), "Single Ed25519 key");
  assert.equal(protection({ multisig: false }), "Single Ed25519 key", "without the address the line is unchanged");
});
