// Strict Content Security Policy with a per-request nonce (§17.9): scripts run only with the
// nonce, nothing loads from a third party, and the page cannot be framed.
import { type NextRequest, NextResponse } from "next/server";

import { isMalformedRecord } from "./lib/missing";

export function proxy(request: NextRequest): NextResponse {
  const nonce = btoa(crypto.randomUUID());
  const api = process.env.SWANOMALY_PUBLIC_API ?? "";
  const ws = api.replace(/^http/, "ws");
  const dev = process.env.NODE_ENV === "development" ? " 'unsafe-eval'" : "";
  const csp = [
    "default-src 'self'",
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${dev}`,
    `style-src 'self' 'nonce-${nonce}'`,
    "img-src 'self' data:",
    "font-src 'self'",
    `connect-src 'self' ${api} ${ws}`.trim(),
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    "upgrade-insecure-requests",
  ].join("; ");
  const headers = new Headers(request.headers);
  headers.set("x-nonce", nonce);
  headers.set("Content-Security-Policy", csp);
  // The rewrite keeps the protocol the server really listens on: behind the reverse proxy the request says https, and a
  // destination built from it is taken for an external site (seen on the website, 500 instead of 404).
  const missing = new URL("/_missing", request.url);
  missing.protocol = "http:";
  const response = isMalformedRecord(request.nextUrl.pathname)
    ? NextResponse.rewrite(missing, { request: { headers } })
    : NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", csp);
  return response;
}

export const config = {
  matcher: [{ source: "/((?!_next/static|_next/image|favicon.ico).*)" }],
};
