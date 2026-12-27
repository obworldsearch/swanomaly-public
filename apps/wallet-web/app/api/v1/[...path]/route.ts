// Same-origin bridge to the public API: the browser reaches only the routes the wallet needs, so the
// CSP can keep connect-src at 'self'. Only public data and already-signed transactions pass here.
import { forwardedFor } from "@swanomaly/sdk/forwarded";
import { type NextRequest, NextResponse } from "next/server";

import { readCapped } from "../../../../lib/bridge-body.ts";

const MAX_BODY = 64 * 1024 * 2;
const READ = [/^status$/, /^blocks\/\d{1,10}$/, /^address\/[a-z0-9]{1,90}$/, /^address\/[a-z0-9]{1,90}\/txs$/, /^address\/[a-z0-9]{1,90}\/rewards$/, /^tx\/[0-9a-f]{64}$/];

function upstream(): string {
  return process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
}

async function forward(url: string, init?: RequestInit): Promise<NextResponse> {
  try {
    const r = await fetch(url, { ...init, cache: "no-store" });
    return new NextResponse(await r.text(), {
      status: r.status,
      headers: { "content-type": r.headers.get("content-type") ?? "application/json", "cache-control": "no-store" },
    });
  } catch {
    return NextResponse.json({ error: "the network is unreachable" }, { status: 502 });
  }
}

export async function GET(request: NextRequest, ctx: { params: Promise<{ path: string[] }> }) {
  const path = (await ctx.params).path.join("/");
  if (!READ.some((r) => r.test(path))) return NextResponse.json({ error: "not found" }, { status: 404 });
  const limit = request.nextUrl.searchParams.get("limit");
  const query = limit && /^\d{1,3}$/.test(limit) ? `?limit=${limit}` : "";
  return forward(`${upstream()}/v1/${path}${query}`, { headers: forwardedFor(request.headers) });
}

export async function POST(request: NextRequest, ctx: { params: Promise<{ path: string[] }> }) {
  if ((await ctx.params).path.join("/") !== "tx") return NextResponse.json({ error: "not found" }, { status: 404 });
  // The size is checked before the body is read (declared length first, then a capped read): 64 KiB of transaction is 128 KiB of JSON hex.
  const body = await readCapped(request, MAX_BODY);
  if (!body.ok) return NextResponse.json({ error: "transaction too large" }, { status: 413 });
  return forward(`${upstream()}/v1/tx`, { method: "POST", headers: { ...forwardedFor(request.headers), "content-type": "application/json" }, body: body.text });
}
