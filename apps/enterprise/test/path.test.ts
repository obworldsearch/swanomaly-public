import assert from "node:assert/strict";
import { test } from "node:test";

import { segment } from "../lib/path.ts";

// Review 2026-12-19, E-2: server actions put ids typed in forms into API paths.
test("an id is one plain name; anything that could change the path is refused", () => {
  assert.equal(segment("abc-123"), "abc-123");
  assert.equal(segment("3f2b8c1e-0d4a-4c55-9a3e-7b1d2e4f5a6b"), "3f2b8c1e-0d4a-4c55-9a3e-7b1d2e4f5a6b");
  assert.equal(segment(" spaced "), "spaced");
  for (const bad of ["../../api-clients/x/revoke", "a/b", "a?b", "a#b", "a%2Fb", "a b", "", "  ", ".", "..", "x".repeat(129)]) {
    assert.throws(() => segment(bad), bad);
  }
});
