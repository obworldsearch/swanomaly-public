// The other public addresses of the project, from this server's variables, else from the domain of the public API.
import { publicApiBase } from "./api.ts";

const domain = (): string | null => /^https:\/\/api\.([a-z0-9.-]+)\/?$/i.exec(publicApiBase())?.[1] ?? null;

/** The project's website, or null on a local machine: no link then. */
export function websiteUrl(): string | null {
  const d = domain();
  return process.env.SWANOMALY_SITE_URL?.replace(/\/$/, "") ?? (d ? `https://${d}` : null);
}

/** The research service (read only): its files, reports and data. */
export function discoveryUrl(): string {
  return process.env.SWANOMALY_DISCOVERY_URL?.replace(/\/$/, "") ?? `https://discovery.${domain() ?? "swanomaly.org"}`;
}

/** This application's own address. */
export function ownOrigin(): string {
  const explicit = process.env.SWANOMALY_EXPLORER_URL;
  if (explicit) return explicit.replace(/\/$/, "");
  const d = domain();
  return d ? `https://explorer.${d}` : "http://localhost:3100";
}
