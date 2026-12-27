import assert from "node:assert/strict";
import { test } from "node:test";

import { forwardedFor } from "../src/forwarded.ts";

const from = (value?: string) => forwardedFor(new Headers(value === undefined ? {} : { "x-forwarded-for": value }));

test("the visitor's address is passed on, and only the one the reverse proxy wrote", () => {
  assert.deepEqual(from("203.0.113.9"), { "x-forwarded-for": "203.0.113.9" });
  assert.deepEqual(from("2001:db8::2"), { "x-forwarded-for": "2001:db8::2" });
  // A client that sends its own header cannot choose its address: what it wrote is in front of what the proxy saw.
  assert.deepEqual(from("198.51.100.1, 203.0.113.9"), { "x-forwarded-for": "203.0.113.9" });
  assert.deepEqual(from("127.0.0.1,203.0.113.9"), { "x-forwarded-for": "203.0.113.9" });
});

test("nothing is passed on when there is no usable address", () => {
  assert.deepEqual(from(), {});
  for (const bad of ["", "junk", "203.0.113.9, junk", "203.0.113.9,", "999.1.1.1", "203.0.113.9:80"]) assert.deepEqual(from(bad), {}, bad);
});
