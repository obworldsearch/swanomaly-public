// The encrypted seed vault (§17.2 web wallet): the recovery phrase is encrypted in the browser with
// AES-256-GCM under a key from a passkey's PRF output (HKDF-SHA256) or, as a fallback, from a password
// through Argon2id. Only the encrypted record is stored (IndexedDB, by the app); servers never see it.
import { argon2idAsync } from "@noble/hashes/argon2.js";
import { hkdf } from "@noble/hashes/hkdf.js";
import { sha256 } from "@noble/hashes/sha2.js";

/** Argon2id parameters: RFC 9106 §4, second recommended option (t = 3, p = 4, m = 64 MiB). */
export const ARGON2_DEFAULT = { t: 3, p: 4, m: 64 * 1024 } as const;

export type KeySource =
  | { kind: "password"; salt: string; t: number; p: number; m: number }
  | { kind: "passkey"; salt: string; credentialId: string };

/** What the app stores: no secret in clear. */
export interface VaultRecord {
  version: 1;
  source: KeySource;
  iv: string;
  ciphertext: string;
}

const b64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const random = (n: number) => crypto.getRandomValues(new Uint8Array(n));

async function aesKey(raw: Uint8Array): Promise<CryptoKey> {
  return crypto.subtle.importKey("raw", raw as BufferSource, "AES-GCM", false, ["encrypt", "decrypt"]);
}

async function keyFrom(source: KeySource, secret: Uint8Array): Promise<Uint8Array> {
  const salt = unb64(source.salt);
  if (source.kind === "password") {
    return argon2idAsync(secret, salt, { t: source.t, p: source.p, m: source.m, dkLen: 32 });
  }
  return hkdf(sha256, secret, salt, new TextEncoder().encode("swanomaly/v1/wallet-vault"), 32);
}

async function seal(source: KeySource, secret: Uint8Array, phrase: string): Promise<VaultRecord> {
  const iv = random(12);
  const key = await aesKey(await keyFrom(source, secret));
  const additional = new TextEncoder().encode(JSON.stringify(source));
  const ct = new Uint8Array(
    await crypto.subtle.encrypt({ name: "AES-GCM", iv: iv as BufferSource, additionalData: additional as BufferSource }, key, new TextEncoder().encode(phrase) as BufferSource),
  );
  return { version: 1, source, iv: b64(iv), ciphertext: b64(ct) };
}

/** Encrypts a phrase under a password (Argon2id). */
export async function lockWithPassword(phrase: string, password: string, params: { t: number; p: number; m: number } = ARGON2_DEFAULT): Promise<VaultRecord> {
  if (password.length < 12) throw new Error("a wallet password has at least 12 characters");
  return seal({ kind: "password", salt: b64(random(16)), ...params }, new TextEncoder().encode(password), phrase);
}

/** Encrypts a phrase under a passkey's PRF output (32 bytes from WebAuthn's PRF extension). */
export async function lockWithPasskey(phrase: string, prfOutput: Uint8Array, credentialId: string, salt: Uint8Array): Promise<VaultRecord> {
  if (prfOutput.length < 32) throw new Error("the passkey PRF output is 32 bytes");
  return seal({ kind: "passkey", salt: b64(salt), credentialId }, prfOutput, phrase);
}

/** Decrypts a record with the password or the PRF output; throws on a wrong secret. */
export async function unlock(record: VaultRecord, secret: string | Uint8Array): Promise<string> {
  const raw = typeof secret === "string" ? new TextEncoder().encode(secret) : secret;
  const key = await aesKey(await keyFrom(record.source, raw));
  const additional = new TextEncoder().encode(JSON.stringify(record.source));
  try {
    const pt = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: unb64(record.iv) as BufferSource, additionalData: additional as BufferSource },
      key,
      unb64(record.ciphertext) as BufferSource,
    );
    return new TextDecoder().decode(pt);
  } catch {
    throw new Error("wrong password or passkey");
  }
}

/** The PRF salt input of a passkey (stored with the record; not secret). */
export function newPrfSalt(): Uint8Array {
  return random(32);
}
