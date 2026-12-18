// The public API as seen from the explorer's server components and from the browser.
import { createClient } from "@swanomaly/sdk";

/** Server side: the API origin inside the deployment (SWANOMALY_API), else the public one (runtime
 * variables, not NEXT_PUBLIC_*: one build serves any deployment). */
export function api() {
  const baseUrl = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  return createClient({ baseUrl, fetch: (input, init) => fetch(input, { ...init, cache: "no-store" }) });
}

/** Browser side: the public API origin (live stream, polling fallback). */
export function publicApiBase(): string {
  return process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
}
