// The published release, if any (ADR 0070): `release.json` written by tools/release/publish.mjs,
// read at request time from SWANOMALY_RELEASE_MANIFEST (a path) or public/downloads/release.json.
import { readFile } from "node:fs/promises";
import { join } from "node:path";

/** The mainnet site signing public key (tools/release/keys/swanomaly-release-mainnet.pub; a test keeps them equal). */
export const RELEASE_PUBLIC_KEY = "RWQsXWw0lq3gztKDJr+EnmuHs4GG/MnQr4GNfIJQds2i5RTVAeDOfm13";
export const RELEASE_KEY_ID = "CEE0AD96346C5D2C";

export type Platform = "windows" | "macos" | "linux" | "android";

export interface ReleaseFile {
  name: string;
  platform: Platform;
  arch: string;
  kind: string;
  label: string;
  size: number;
  sha256: string;
  url: string;
  signature: string;
}

export interface Release {
  version: string;
  date: string;
  files: ReleaseFile[];
  checksums: string;
}

function valid(r: unknown): r is Release {
  const x = r as Release;
  return (
    typeof x?.version === "string" &&
    typeof x.date === "string" &&
    Array.isArray(x.files) &&
    x.files.every((f) => typeof f.name === "string" && /^[0-9a-f]{64}$/.test(f.sha256) && typeof f.url === "string" && typeof f.signature === "string")
  );
}

/** The release manifest, or null when none is published (or it does not parse). */
export async function loadRelease(): Promise<Release | null> {
  const path = process.env.SWANOMALY_RELEASE_MANIFEST ?? join(process.cwd(), "public", "downloads", "release.json");
  try {
    const parsed: unknown = JSON.parse(await readFile(path, "utf8"));
    return valid(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

/** The platform a browser's User-Agent names (server-side detection, no script). */
export function platformOf(userAgent: string | null): Platform | null {
  const ua = userAgent ?? "";
  if (/Android/i.test(ua)) return "android";
  if (/iPhone|iPad|iPod/i.test(ua)) return null;
  if (/Windows/i.test(ua)) return "windows";
  if (/Mac OS X|Macintosh/i.test(ua)) return "macos";
  if (/Linux|X11/i.test(ua)) return "linux";
  return null;
}

/** Megabytes with one decimal. */
export function megabytes(bytes: number): string {
  return (Math.round(bytes / 104_857.6) / 10).toFixed(1);
}
