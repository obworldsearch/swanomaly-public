// Server side only. A server that calls the public API for a visitor (website, explorer) must say who the visitor is: the API limits
// requests per client address and believes X-Forwarded-For from that server's address, so without it every visitor shares one bucket.
import { isIP } from "node:net";

/**
 * The header to send to the API for a request that arrived with `incoming` headers. Only the last entry is passed on: it is the one
 * the reverse proxy wrote (the address it saw), so whatever a client put before it is dropped. Anything that is not an address is dropped.
 */
export function forwardedFor(incoming: Headers): Record<string, string> {
  const last = incoming.get("x-forwarded-for")?.split(",").pop()?.trim() ?? "";
  return isIP(last) ? { "x-forwarded-for": last } : {};
}
