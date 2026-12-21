// Server only (Node): reads the founder's ledger file and checks the two founder signatures over exactly the text it shows.
//
// The rule is the confirmation rule of the private workflow: at least two DISTINCT founder keys, every signature valid, every key
// one of the founder keys the deployment names (SWANOMALY_DISCOVERY_FOUNDER_KEYS). A file that fails anywhere is treated as no
// file: the page shows the empty state and the server logs the place, never the content.
//
// What this does NOT protect against: the founder's keys are only as safe as the founder keeps them, and a signature proves
// who approved a text, not that the text is true (ADR 0100: the records are checked for completeness, not for truth).
import { createHash, createPrivateKey, createPublicKey, sign as edSign, verify as edVerify } from "node:crypto";
import { readFileSync, statSync } from "node:fs";

import { LIMITS, Refused, parseLedger, signedText, splitSignature, type Ledger, FIXTURE_MARK } from "./ledger.ts";

/** Distinct founder keys a ledger needs (the confirmation rule: two). */
export const FOUNDER_SIGNATURES = 2;

const SPKI = Buffer.from("302a300506032b6570032100", "hex");
const PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");

/** The 32 bytes the founder keys sign. */
export const digestOf = (ledger: unknown): Buffer => createHash("sha256").update(signedText(ledger), "utf8").digest();

const publicKey = (hex: string) => createPublicKey({ key: Buffer.concat([SPKI, Buffer.from(hex, "hex")]), format: "der", type: "spki" });

/** Signs a ledger's digest with a 32-byte hex secret key; returns the `<public key>:<signature>` line. Used by the founder's tool and by tests. */
export function signLine(secretHex: string, digest: Buffer): string {
  if (!/^[0-9a-f]{64}$/.test(secretHex)) throw new Error("a secret key is 32 bytes of hex");
  const priv = createPrivateKey({ key: Buffer.concat([PKCS8, Buffer.from(secretHex, "hex")]), format: "der", type: "pkcs8" });
  const pub = createPublicKey(priv).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  return `${pub}:${edSign(null, digest, priv).toString("hex")}`;
}

export interface Signer {
  /** The founder key, 64 hex characters. */
  key: string;
}
export interface VerifiedLedger {
  ledger: Ledger;
  /** SHA-256 of the signed text, hex: what the founder keys signed. */
  digest: string;
  signers: Signer[];
  /** True when an entry is a test entry (tests and screenshots only). */
  fixture: boolean;
  /** The file's own bytes, served as they are so anyone can check them offline. */
  raw: string;
}

export interface VerifyOptions {
  network: string;
  founderKeys: readonly string[];
  allowFixture?: boolean;
}

/** The founder keys named by a deployment: 64-hex entries separated by commas or spaces. Anything else is ignored. */
export function parseKeys(value: string | undefined): string[] {
  return [...new Set((value ?? "").split(/[\s,]+/).map((k) => k.trim().toLowerCase()).filter((k) => /^[0-9a-f]{64}$/.test(k)))];
}

/** Checks a parsed file. Returns what may be shown, or null (and logs the place of the refusal). */
export function verifyLedgerFile(file: unknown, raw: string, options: VerifyOptions): VerifiedLedger | null {
  try {
    if (typeof file !== "object" || file === null || Array.isArray(file)) throw new Refused("discovery ledger refused at file");
    const o = file as Record<string, unknown>;
    if (Object.keys(o).length !== 2 || !("ledger" in o) || !("signatures" in o)) throw new Refused("discovery ledger refused at file (its fields)");
    const ledger = parseLedger(o.ledger, { network: options.network, allowFixture: options.allowFixture });
    if (!Array.isArray(o.signatures) || o.signatures.length < FOUNDER_SIGNATURES || o.signatures.length > LIMITS.signatures) {
      throw new Refused("discovery ledger refused at signatures");
    }
    const digest = digestOf(ledger);
    const signers: Signer[] = [];
    for (const line of o.signatures) {
      const s = splitSignature(line);
      if (!s || !options.founderKeys.includes(s.key) || signers.some((x) => x.key === s.key)) throw new Refused("discovery ledger refused at signatures");
      if (!edVerify(null, digest, publicKey(s.key), Buffer.from(s.signature, "hex"))) throw new Refused("discovery ledger refused at signatures");
      signers.push({ key: s.key });
    }
    return { ledger, digest: digest.toString("hex"), signers, fixture: ledger.entries.some((e) => e.title.startsWith(FIXTURE_MARK)), raw };
  } catch (e) {
    if (e instanceof Refused) {
      console.warn(e.message);
      return null;
    }
    throw e;
  }
}

/** What the explorer and the website read: the file named by SWANOMALY_DISCOVERY_LEDGER, or nothing. */
export function loadLedger(options: VerifyOptions, path: string | undefined): VerifiedLedger | null {
  if (!path) return null;
  if (options.founderKeys.length < FOUNDER_SIGNATURES) return null;
  try {
    if (statSync(path).size > LIMITS.bytes) return null;
    const raw = readFileSync(path, "utf8");
    return verifyLedgerFile(JSON.parse(raw), raw, options);
  } catch {
    console.warn("discovery ledger unreadable");
    return null;
  }
}

/** The same, configured from the environment (the one place the variables are named). */
export function loadLedgerFromEnv(env: Record<string, string | undefined> = process.env): VerifiedLedger | null {
  return loadLedger(
    {
      network: env.SWANOMALY_DISCOVERY_NETWORK ?? "mainnet",
      founderKeys: parseKeys(env.SWANOMALY_DISCOVERY_FOUNDER_KEYS),
      // Tests and screenshots only. A production deployment never sets it, and a fixture is marked on the page.
      allowFixture: env.SWANOMALY_DISCOVERY_ALLOW_FIXTURE === "1",
    },
    env.SWANOMALY_DISCOVERY_LEDGER,
  );
}
