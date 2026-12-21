// The wallet bridge must refuse an oversized body BEFORE buffering it (review finding A-4): a declared length over the cap is refused at once,
// and a body with no or a false length is read as a stream and cut off at the cap, never held whole.
import assert from "node:assert/strict";
import { test } from "node:test";

import { readCapped } from "../lib/bridge-body.ts";

const CAP = 128 * 1024;

/** A request whose body streams `chunks` chunks of `size` bytes and counts how many chunks were pulled. */
function streamed(chunks: number, size: number, headers: Record<string, string> = {}) {
  let pulled = 0;
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      if (pulled >= chunks) return controller.close();
      pulled += 1;
      controller.enqueue(new Uint8Array(size).fill(97));
    },
  });
  const request = new Request("http://localhost/api/v1/tx", { method: "POST", body, headers, duplex: "half" } as RequestInit);
  return { request, pulled: () => pulled };
}

test("a body within the cap is read whole", async () => {
  const { request } = streamed(2, 1000);
  const r = await readCapped(request, CAP);
  assert.equal(r.ok, true);
  assert.equal(r.ok && r.text.length, 2000);
});

test("a declared length over the cap is refused without reading a byte", async () => {
  const { request, pulled } = streamed(5, 1000, { "content-length": String(30_000_000) });
  const r = await readCapped(request, CAP);
  assert.equal(r.ok, false);
  assert.ok(pulled() <= 1, "the body was not consumed (the runtime pre-pulls one chunk at most)");
});

test("a body with no length is cut off at the cap, not buffered whole", async () => {
  // 3,000 chunks of 1 KiB would be 3 MB: the reader must stop shortly after 128 KiB.
  const { request, pulled } = streamed(3000, 1024);
  const r = await readCapped(request, CAP);
  assert.equal(r.ok, false);
  assert.ok(pulled() < 400, `read ${pulled()} chunks before stopping`);
});

test("a false small length does not let a large body through", async () => {
  const { request } = streamed(300, 1024, { "content-length": "10" });
  const r = await readCapped(request, CAP);
  assert.equal(r.ok, false);
});

test("an absent body is an empty text", async () => {
  const r = await readCapped(new Request("http://localhost/api/v1/tx", { method: "POST" }), CAP);
  assert.deepEqual(r, { ok: true, text: "" });
});
