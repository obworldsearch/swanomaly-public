// Addresses of the explorer that no record can ever answer. The loading screens send the status before the page itself
// runs, so a page that calls notFound() answers 200; the proxy rewrites these to a real 404 first. A well-formed
// identifier that simply does not exist is only known after reading the chain and still answers 200.
import { classify } from "./format.ts";

const DYNAMIC: Record<string, (segment: string) => boolean> = {
  block: (s) => ["height", "hash"].includes(classify(s).kind),
  tx: (s) => classify(s).kind === "hash",
  address: (s) => classify(s).kind === "address",
  tables: (s) => /^\d{1,6}$/.test(s) || classify(s).kind === "table",
  discoveries: (s) => /^[1-9]\d{0,6}$/.test(s),
};

/** True when the address is a record page whose identifier is malformed. */
export function isMalformedRecord(pathname: string): boolean {
  const [, first = "", second, ...rest] = pathname.replace(/\/+$/, "").split("/");
  const valid = Object.hasOwn(DYNAMIC, first) ? DYNAMIC[first] : undefined;
  return valid !== undefined && second !== undefined && rest.length === 0 && !valid(second);
}
