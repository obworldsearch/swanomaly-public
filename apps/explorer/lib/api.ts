// The public API as seen from the explorer's server components and from the browser.
import { headers } from "next/headers";
import { unstable_rethrow } from "next/navigation";

import { createClient } from "@swanomaly/sdk";
import { forwardedFor } from "@swanomaly/sdk/forwarded";

/** The visitor's address for the API's per-client limit (see the SDK); nothing outside a page request. */
async function visitor(): Promise<Record<string, string>> {
  try {
    return forwardedFor(await headers());
  } catch (e) {
    unstable_rethrow(e);
    return {};
  }
}

/** fetch for a server-side read of the API: never cached, sent on behalf of the visitor, and given up after 8 s. */
export const serverFetch: typeof fetch = async (input, init) => {
  const h = new Headers(init?.headers);
  for (const [k, v] of Object.entries(await visitor())) h.set(k, v);
  return fetch(input, { ...init, headers: h, cache: "no-store", signal: init?.signal ?? AbortSignal.timeout(8000) });
};

/** Server side: the API origin inside the deployment (SWANOMALY_API), else the public one (runtime
 * variables, not NEXT_PUBLIC_*: one build serves any deployment). */
export function api() {
  const baseUrl = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  // A read that gets no answer within 8 s fails (each page read falls back on its own) instead of holding the whole page.
  return createClient({ baseUrl, fetch: serverFetch });
}

/** Browser side: the public API origin (live stream, polling fallback). */
export function publicApiBase(): string {
  return process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
}
