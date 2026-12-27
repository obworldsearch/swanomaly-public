// Strict Content Security Policy with a per-request nonce (§17.9): scripts run only with the
// nonce, nothing loads from a third party, and the page cannot be framed.
import { type NextRequest, NextResponse } from "next/server";

import { missingRewriteTarget } from "./lib/missing-rewrite";
import { isSciencePath, loadScience } from "./lib/science";
import { isMissingPage } from "./lib/site";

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
  // ADR 0107: a hidden Science page is a missing page, status included. This is decided here
  // because the loading screen sends the status before the page itself runs.
  const path = request.nextUrl.pathname;
  const hidden = (isSciencePath(path) && !loadScience()) || isMissingPage(path);
  const response = hidden
    ? NextResponse.rewrite(missingRewriteTarget(request.url), { request: { headers } })
    : NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", csp);
  return response;
}

export const config = {
  matcher: [{ source: "/((?!_next/static|_next/image|favicon.ico).*)" }],
};
