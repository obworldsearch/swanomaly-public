// Reading a request body with a byte cap, so the wallet bridge never buffers more than it will forward (review finding A-4).
// A declared Content-Length over the cap is refused before a byte is read; a body with no length, or a length that lies, is read as a
// stream and abandoned as soon as it passes the cap.

export type Capped = { ok: true; text: string } | { ok: false };

export async function readCapped(request: Request, maxBytes: number): Promise<Capped> {
  const declared = request.headers.get("content-length");
  if (declared !== null) {
    const n = Number(declared);
    if (!Number.isFinite(n) || n < 0 || n > maxBytes) return { ok: false };
  }
  const stream = request.body;
  if (stream === null) return { ok: true, text: "" };
  const reader = stream.getReader();
  const parts: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      // Stop the upload: nothing more is read, and the connection is told to give up.
      await reader.cancel().catch(() => undefined);
      return { ok: false };
    }
    parts.push(value);
  }
  const all = new Uint8Array(total);
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.byteLength;
  }
  return { ok: true, text: new TextDecoder().decode(all) };
}
