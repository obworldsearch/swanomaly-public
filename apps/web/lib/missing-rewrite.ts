// Where the proxy (apps/web/proxy.ts) rewrites a hidden or missing page to.

/**
 * The destination keeps the request's host but takes the protocol the server really listens on. Behind the reverse proxy the
 * request carries `x-forwarded-proto: https` while the server itself speaks plain http (next start -H 127.0.0.1), so a destination
 * built from the request URL alone (https://localhost:PORT/_missing) is taken for an external site: Next tries to proxy to it over
 * TLS, fails, and answers 500 instead of 404 (seen on the live site on 2026-12-21, journal: "Failed to proxy
 * https://localhost:3200/_missing"). With the real protocol the rewrite stays internal.
 */
export function missingRewriteTarget(requestUrl: string): URL {
  const target = new URL("/_missing", requestUrl);
  target.protocol = "http:";
  return target;
}
