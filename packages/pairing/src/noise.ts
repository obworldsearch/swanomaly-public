// Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s (Noise Protocol Framework, revision 34; ADR 0017 Q-05):
// the same handshake as the Rust relay crate (snow), byte for byte, on audited primitives.
//   XX:  -> e  |  <- e, ee, s, es  |  -> s, se          psk3: psk token at the end of message 3
import { chacha20poly1305 } from "@noble/ciphers/chacha.js";
import { x25519 } from "@noble/curves/ed25519.js";
import { blake2s } from "@noble/hashes/blake2.js";
import { hmac } from "@noble/hashes/hmac.js";

export const PROTOCOL = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const HASHLEN = 32;
const DHLEN = 32;
const TAG = 16;
const EMPTY = new Uint8Array(0);

const concat = (...parts: Uint8Array[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
};

export class NoiseError extends Error {}

/** HKDF of the Noise specification (§4.3) with HMAC-BLAKE2s. */
function hkdf(ck: Uint8Array, ikm: Uint8Array, n: 2 | 3): Uint8Array[] {
  const tempKey = hmac(blake2s, ck, ikm);
  const o1 = hmac(blake2s, tempKey, new Uint8Array([1]));
  const o2 = hmac(blake2s, tempKey, concat(o1, new Uint8Array([2])));
  if (n === 2) return [o1, o2];
  return [o1, o2, hmac(blake2s, tempKey, concat(o2, new Uint8Array([3])))];
}

/** CipherState (§5.1): ChaChaPoly with a 64-bit little-endian counter. */
export class CipherState {
  private k: Uint8Array | null = null;
  private n = 0n;

  constructor(k?: Uint8Array) {
    if (k) this.k = k;
  }

  hasKey(): boolean {
    return this.k !== null;
  }

  private nonce(): Uint8Array {
    if (this.n >= 0xffff_ffff_ffff_ffffn) throw new NoiseError("nonce exhausted");
    const out = new Uint8Array(12);
    new DataView(out.buffer).setBigUint64(4, this.n, true);
    return out;
  }

  encrypt(ad: Uint8Array, pt: Uint8Array): Uint8Array {
    if (!this.k) return pt;
    const ct = chacha20poly1305(this.k, this.nonce(), ad).encrypt(pt);
    this.n += 1n;
    return ct;
  }

  decrypt(ad: Uint8Array, ct: Uint8Array): Uint8Array {
    if (!this.k) return ct;
    let pt: Uint8Array;
    try {
      pt = chacha20poly1305(this.k, this.nonce(), ad).decrypt(ct);
    } catch {
      throw new NoiseError("decryption failed (wrong key, tampering or replay)");
    }
    this.n += 1n;
    return pt;
  }
}

/** SymmetricState (§5.2). */
class SymmetricState {
  h: Uint8Array;
  ck: Uint8Array;
  cs = new CipherState();

  constructor() {
    const name = new TextEncoder().encode(PROTOCOL);
    this.h = name.length <= HASHLEN ? concat(name, new Uint8Array(HASHLEN - name.length)) : blake2s(name);
    this.ck = this.h;
  }

  mixKey(ikm: Uint8Array) {
    const [ck, k] = hkdf(this.ck, ikm, 2) as [Uint8Array, Uint8Array];
    this.ck = ck;
    this.cs = new CipherState(k);
  }

  mixHash(data: Uint8Array) {
    this.h = blake2s(concat(this.h, data));
  }

  mixKeyAndHash(ikm: Uint8Array) {
    const [ck, th, k] = hkdf(this.ck, ikm, 3) as [Uint8Array, Uint8Array, Uint8Array];
    this.ck = ck;
    this.mixHash(th);
    this.cs = new CipherState(k);
  }

  encryptAndHash(pt: Uint8Array): Uint8Array {
    const ct = this.cs.encrypt(this.h, pt);
    this.mixHash(ct);
    return ct;
  }

  decryptAndHash(ct: Uint8Array): Uint8Array {
    const pt = this.cs.decrypt(this.h, ct);
    this.mixHash(ct);
    return pt;
  }

  split(): [CipherState, CipherState] {
    const [k1, k2] = hkdf(this.ck, EMPTY, 2) as [Uint8Array, Uint8Array];
    return [new CipherState(k1), new CipherState(k2)];
  }
}

export interface KeyPair {
  privateKey: Uint8Array;
  publicKey: Uint8Array;
}

export function keyPairFrom(privateKey: Uint8Array): KeyPair {
  return { privateKey, publicKey: x25519.getPublicKey(privateKey) };
}

export function generateKeyPair(): KeyPair {
  return keyPairFrom(x25519.utils.randomSecretKey());
}

const dh = (k: KeyPair, pub: Uint8Array) => x25519.getSharedSecret(k.privateKey, pub);

/** Transport after the handshake: `send` encrypts, `receive` decrypts, each with its own counter. */
export interface Transport {
  send: CipherState;
  receive: CipherState;
  /** The peer's static public key. */
  remoteStatic: Uint8Array;
}

export interface HandshakeOptions {
  s: KeyPair;
  psk: Uint8Array;
  prologue: Uint8Array;
  /** Fixed ephemeral key: test vectors only. */
  e?: KeyPair | undefined;
}

/** One side of an XXpsk3 handshake, driven message by message. */
export class Handshake {
  private ss = new SymmetricState();
  private e: KeyPair | null = null;
  private re: Uint8Array | null = null;
  private rs: Uint8Array | null = null;
  private step = 0;

  readonly initiator: boolean;
  private readonly o: HandshakeOptions;

  constructor(initiator: boolean, o: HandshakeOptions) {
    this.initiator = initiator;
    this.o = o;
    if (o.psk.length !== 32) throw new NoiseError("the pre-shared key is 32 bytes");
    this.ss.mixHash(o.prologue);
  }

  /** The remote static key, once received. */
  remoteStatic(): Uint8Array | null {
    return this.rs;
  }

  private writeE(): Uint8Array {
    this.e = this.o.e ?? generateKeyPair();
    this.ss.mixHash(this.e.publicKey);
    this.ss.mixKey(this.e.publicKey); // psk modifier: "e" also mixes the key
    return this.e.publicKey;
  }

  private readE(msg: Uint8Array, at: number): number {
    this.re = msg.slice(at, at + DHLEN);
    if (this.re.length !== DHLEN) throw new NoiseError("short message");
    this.ss.mixHash(this.re);
    this.ss.mixKey(this.re);
    return at + DHLEN;
  }

  private readS(msg: Uint8Array, at: number): number {
    const len = DHLEN + (this.ss.cs.hasKey() ? TAG : 0);
    const chunk = msg.slice(at, at + len);
    if (chunk.length !== len) throw new NoiseError("short message");
    this.rs = this.ss.decryptAndHash(chunk);
    return at + len;
  }

  private need<T>(v: T | null): T {
    if (v === null) throw new NoiseError("handshake out of order");
    return v;
  }

  /** Writes the next handshake message (empty payload). */
  write(payload: Uint8Array = EMPTY): Uint8Array {
    const parts: Uint8Array[] = [];
    if (this.initiator && this.step === 0) {
      parts.push(this.writeE());
    } else if (!this.initiator && this.step === 1) {
      parts.push(this.writeE());
      this.ss.mixKey(dh(this.need(this.e), this.need(this.re))); // ee
      parts.push(this.ss.encryptAndHash(this.o.s.publicKey)); // s
      this.ss.mixKey(dh(this.o.s, this.need(this.re))); // es: DH(initiator e, responder s)
    } else if (this.initiator && this.step === 2) {
      parts.push(this.ss.encryptAndHash(this.o.s.publicKey)); // s
      this.ss.mixKey(dh(this.o.s, this.need(this.re))); // se
      this.ss.mixKeyAndHash(this.o.psk); // psk
    } else {
      throw new NoiseError("not this side's turn");
    }
    parts.push(this.ss.encryptAndHash(payload));
    this.step += 1;
    return concat(...parts);
  }

  /** Reads the peer's next handshake message; returns its payload. */
  read(msg: Uint8Array): Uint8Array {
    let at = 0;
    if (!this.initiator && this.step === 0) {
      at = this.readE(msg, at);
    } else if (this.initiator && this.step === 1) {
      at = this.readE(msg, at);
      this.ss.mixKey(dh(this.need(this.e), this.need(this.re))); // ee
      at = this.readS(msg, at);
      this.ss.mixKey(dh(this.need(this.e), this.need(this.rs))); // es
    } else if (!this.initiator && this.step === 2) {
      at = this.readS(msg, at);
      this.ss.mixKey(dh(this.need(this.e), this.need(this.rs))); // se
      this.ss.mixKeyAndHash(this.o.psk); // psk
    } else {
      throw new NoiseError("not this side's turn");
    }
    const payload = this.ss.decryptAndHash(msg.slice(at));
    this.step += 1;
    return payload;
  }

  /** The transport once the three messages are done. */
  finish(): Transport {
    if (this.step !== 3) throw new NoiseError("handshake not finished");
    const [c1, c2] = this.ss.split();
    return { send: this.initiator ? c1 : c2, receive: this.initiator ? c2 : c1, remoteStatic: this.need(this.rs) };
  }
}
