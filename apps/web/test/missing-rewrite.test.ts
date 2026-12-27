import assert from "node:assert/strict";
import test from "node:test";

import { missingRewriteTarget } from "../lib/missing-rewrite.ts";

// Live defect of 2026-12-21: behind the reverse proxy the request URL says https while the server speaks http, and a rewrite to
// https://localhost:PORT/_missing was proxied over TLS and failed (500 instead of 404).
test("the rewrite target uses the protocol the server listens on, even when https was forwarded", () => {
  assert.equal(missingRewriteTarget("https://localhost:3200/science").href, "http://localhost:3200/_missing");
});

test("the rewrite target keeps the host and the port of the request and drops the path and the query", () => {
  assert.equal(missingRewriteTarget("http://localhost:3100/domains/nothing?x=1").href, "http://localhost:3100/_missing");
});
