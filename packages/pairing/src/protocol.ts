// The rig pairing protocol of swanomaly-device-relay (ADR 0042), for the phone: pairing codes, relay
// envelopes, rig messages, key pinning and rotation. Mirrors crates/device-relay/src/pairing.rs.
import { blake3 } from "@noble/hashes/blake3.js";

import { Handshake, type KeyPair, NoiseError, type Transport, generateKeyPair } from "./noise.ts";

export const PROLOGUE = new TextEncoder().encode("swanomaly/v1/rig-pairing");
export const ROTATE_AFTER_SECONDS = 30 * 24 * 3600;
const URI_PREFIX = "swanomaly-pair:v1:";

export const toHex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
export function fromHex(s: string, len?: number): Uint8Array {
  if (!/^([0-9a-f]{2})*$/.test(s) || (len !== undefined && s.length !== len * 2)) throw new Error("bad hex");
  return Uint8Array.from(s.match(/../g) ?? [], (b) => Number.parseInt(b, 16));
}

/** The protocol's tagged hash: BLAKE3 in key-derivation mode. */
export const taggedHash = (tag: string, data: Uint8Array) => blake3(data, { context: new TextEncoder().encode(tag) });

/**
 * The name of a relay as its clients and the relay itself write it: the lowercase host[:port] of its URL, without the scheme, a path or the
 * default port of the scheme (mirrors `relay_id` in crates/device-relay/src/lib.rs).
 */
export function relayId(url: string): string {
  const lower = url.trim().toLowerCase();
  const secure = lower.startsWith("wss://");
  if (!secure && !lower.startsWith("ws://")) throw new Error("not a relay url");
  let authority = lower.slice(secure ? 6 : 5).split(/[/?#]/)[0] ?? "";
  const dflt = secure ? ":443" : ":80";
  if (authority.endsWith(dflt)) authority = authority.slice(0, -dflt.length);
  if (!authority || authority.includes("@")) throw new Error("not a relay url");
  return authority;
}

/**
 * What a device signs to open its mailbox on the relay called `relay`: the relay's name is part of it, so a relay cannot hand another relay's
 * challenge to a device and use the signature there (review 2026-12-19, F5). Mirrors `auth_message` in the Rust crate.
 */
export function authMessage(relay: string, challenge: Uint8Array): Uint8Array {
  const name = new TextEncoder().encode(relay);
  const data = new Uint8Array(2 + name.length + challenge.length);
  data[0] = name.length >> 8;
  data[1] = name.length & 0xff;
  data.set(name, 2);
  data.set(challenge, 2 + name.length);
  return taggedHash("swanomaly/v2/relay-auth", data);
}

/** Mailbox of a relay key: the first 16 bytes of H("swanomaly/v1/relay-mailbox", public key). */
export const mailboxOf = (publicKey: Uint8Array) => taggedHash("swanomaly/v1/relay-mailbox", publicKey).slice(0, 16);

export interface PairingCode {
  relay: string;
  mailbox: Uint8Array;
  psk: Uint8Array;
}

/** Parses `swanomaly-pair:v1:<mailbox hex>:<psk hex>:<relay url>`. */
export function parseCode(uri: string): PairingCode {
  const t = uri.trim();
  if (!t.startsWith(URI_PREFIX)) throw new Error("not an Swanomaly pairing code");
  const [m, k, ...rest] = t.slice(URI_PREFIX.length).split(":");
  const relay = rest.join(":");
  if (!m || !k || !/^wss?:\/\//.test(relay)) throw new Error("not an Swanomaly pairing code");
  return { relay, mailbox: fromHex(m, 16), psk: fromHex(k, 32) };
}

export const formatCode = (c: PairingCode) => `${URI_PREFIX}${toHex(c.mailbox)}:${toHex(c.psk)}:${c.relay}`;

/** Envelope kinds (the Rust `Kind` discriminants). */
export const Kind = { Hello: 0, Reply: 1, Finish: 2, Data: 3 } as const;
export type Kind = (typeof Kind)[keyof typeof Kind];

export interface Envelope {
  from: Uint8Array;
  kind: Kind;
  session: bigint;
  body: Uint8Array;
}

/** Borsh: from [16], kind u8, session u64 LE, body (u32 LE length + bytes). */
export function encodeEnvelope(e: Envelope): Uint8Array {
  if (e.from.length !== 16) throw new Error("mailbox ids are 16 bytes");
  const out = new Uint8Array(16 + 1 + 8 + 4 + e.body.length);
  const v = new DataView(out.buffer);
  out.set(e.from, 0);
  out[16] = e.kind;
  v.setBigUint64(17, e.session, true);
  v.setUint32(25, e.body.length, true);
  out.set(e.body, 29);
  return out;
}

export function decodeEnvelope(b: Uint8Array): Envelope {
  if (b.length < 29) throw new Error("unexpected relay envelope");
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const kind = b[16]! as Kind;
  const len = v.getUint32(25, true);
  if (kind > 3 || b.length !== 29 + len) throw new Error("unexpected relay envelope");
  return { from: b.slice(0, 16), kind, session: v.getBigUint64(17, true), body: b.slice(29) };
}

export type RigStatus = "mining" | "stopped" | "throttled";
export type Action = "start" | "stop";

export type RigMessage =
  | { type: "stats"; status: RigStatus; attempts_per_second: number; temperatures_c: number[]; alerts: string[] }
  | { type: "command"; id: number; action: Action }
  | { type: "command_result"; id: number; ok: boolean }
  | { type: "block_found"; height: number }
  | { type: "rotate"; static_key: string };

const FIELDS: Record<RigMessage["type"], string[]> = {
  stats: ["type", "status", "attempts_per_second", "temperatures_c", "alerts"],
  command: ["type", "id", "action"],
  command_result: ["type", "id", "ok"],
  block_found: ["type", "height"],
  rotate: ["type", "static_key"],
};

/** Parses a rig message; unknown types or fields are refused, as on the Rust side. */
export function parseMessage(json: string): RigMessage {
  const m = JSON.parse(json) as Record<string, unknown>;
  const fields = FIELDS[m.type as RigMessage["type"]];
  if (!fields || Object.keys(m).some((k) => !fields.includes(k)) || fields.some((k) => !(k in m))) throw new Error("unknown rig message");
  // The field names are not enough: the phone renders these values, and `temperatures_c.map` on a string throws on every reconnect of the
  // rig (review 2026-12-19, F6). Types are checked as the Rust side checks them when it decodes.
  const num = (v: unknown) => typeof v === "number" && Number.isFinite(v);
  const uint = (v: unknown) => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
  const ok =
    m.type === "stats"
      ? ["mining", "stopped", "throttled"].includes(m.status as string) &&
        num(m.attempts_per_second) &&
        Array.isArray(m.temperatures_c) &&
        m.temperatures_c.every(num) &&
        Array.isArray(m.alerts) &&
        m.alerts.every((a) => typeof a === "string")
      : m.type === "command"
        ? uint(m.id) && (m.action === "start" || m.action === "stop")
        : m.type === "command_result"
          ? uint(m.id) && typeof m.ok === "boolean"
          : m.type === "block_found"
            ? uint(m.height)
            : typeof m.static_key === "string";
  if (!ok) throw new Error("rig message with a wrong field type");
  return m as unknown as RigMessage;
}

/** A paired rig as the phone remembers it. */
export interface Peer {
  mailbox: Uint8Array;
  psk: Uint8Array;
  pinned: Uint8Array | null;
  announced: Uint8Array | null;
}

export const peerFromCode = (c: PairingCode): Peer => ({ mailbox: c.mailbox, psk: c.psk, pinned: null, announced: null });

const eq = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Whether `remote` may be this rig's key (the pinned one, an announced rotation, or any while none is pinned); pins nothing. */
export function allows(peer: Peer, remote: Uint8Array): boolean {
  return peer.pinned === null || eq(peer.pinned, remote) || (peer.announced !== null && eq(peer.announced, remote));
}

/** Pins the first key; afterwards accepts only the pinned key or an announced rotation. */
export function admit(peer: Peer, remote: Uint8Array): void {
  if (peer.pinned === null) peer.pinned = remote;
  else if (eq(peer.pinned, remote)) return;
  else if (peer.announced && eq(peer.announced, remote)) {
    peer.pinned = remote;
    peer.announced = null;
  } else throw new NoiseError("the peer's key is not the paired one");
}

/** An established session with a rig. */
export class Session {
  private readonly me: Uint8Array;
  readonly peer: Uint8Array;
  readonly id: bigint;
  private readonly t: Transport;
  /** The rig's key and the record to pin it in, kept until a message of the rig has opened. */
  private pending: { record: Peer; key: Uint8Array } | null;

  constructor(me: Uint8Array, peer: Uint8Array, id: bigint, t: Transport, pending: { record: Peer; key: Uint8Array } | null = null) {
    this.me = me;
    this.peer = peer;
    this.id = id;
    this.t = t;
    this.pending = pending;
  }

  seal(m: RigMessage): Uint8Array {
    const body = this.t.send.encrypt(new Uint8Array(0), new TextEncoder().encode(JSON.stringify(m)));
    return encodeEnvelope({ from: this.me, kind: Kind.Data, session: this.id, body });
  }

  open(e: Envelope): RigMessage {
    if (e.kind !== Kind.Data || e.session !== this.id || !eq(e.from, this.peer)) throw new Error("unexpected relay envelope");
    const message = parseMessage(new TextDecoder().decode(this.t.receive.decrypt(new Uint8Array(0), e.body)));
    // A message that opened was sealed with keys that depend on the pairing key: only now is the rig's key pinned. The rig's reply is not
    // covered by that key (XXpsk3), so pinning from it let anyone who could write to the phone's mailbox pin their own key (review F3).
    if (this.pending) {
      admit(this.pending.record, this.pending.key);
      this.pending = null;
    }
    return message;
  }
}

/** The phone's side of a handshake: Hello now, then Finish on the rig's Reply. */
export class Initiator {
  private readonly hs: Handshake;
  readonly session: bigint;
  readonly hello: Uint8Array;

  private readonly me: Uint8Array;
  private readonly peer: Peer;

  constructor(me: Uint8Array, key: KeyPair, peer: Peer, fixed?: { e: KeyPair; session: bigint }) {
    this.me = me;
    this.peer = peer;
    this.hs = new Handshake(true, { s: key, psk: peer.psk, prologue: PROLOGUE, e: fixed?.e });
    this.session = fixed?.session ?? new DataView(crypto.getRandomValues(new Uint8Array(8)).buffer).getBigUint64(0, true);
    this.hello = encodeEnvelope({ from: me, kind: Kind.Hello, session: this.session, body: this.hs.write() });
  }

  /** Handles the Reply; returns the session and the Finish envelope. */
  finish(reply: Envelope): { session: Session; finish: Uint8Array } {
    if (reply.kind !== Kind.Reply || reply.session !== this.session || !eq(reply.from, this.peer.mailbox)) throw new Error("unexpected relay envelope");
    this.hs.read(reply.body);
    const remote = this.hs.remoteStatic() ?? new Uint8Array(0);
    if (!allows(this.peer, remote)) throw new NoiseError("the peer's key is not the paired one");
    const finish = encodeEnvelope({ from: this.me, kind: Kind.Finish, session: this.session, body: this.hs.write() });
    return { session: new Session(this.me, this.peer.mailbox, this.session, this.hs.finish(), { record: this.peer, key: remote }), finish };
  }
}

/** A device's Noise static key with its creation time (unix seconds). */
export interface NoiseKey extends KeyPair {
  created: number;
}

export const newNoiseKey = (now: number): NoiseKey => ({ ...generateKeyPair(), created: now });
export const needsRotation = (k: NoiseKey, now: number) => now - k.created >= ROTATE_AFTER_SECONDS;
