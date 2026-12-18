import assert from "node:assert/strict";
import { test } from "node:test";

import {
  Handshake,
  Initiator,
  Kind,
  NoiseError,
  PROLOGUE,
  admit,
  decodeEnvelope,
  encodeEnvelope,
  formatCode,
  fromHex,
  keyPairFrom,
  mailboxOf,
  needsRotation,
  parseCode,
  parseMessage,
  peerFromCode,
  toHex,
} from "../src/index.ts";
import { ed25519 } from "@noble/curves/ed25519.js";

const fill = (b: number) => new Uint8Array(32).fill(b);

// From swanomaly-device-relay's `noise_vectors_are_stable` (snow 0.10.0): Hello, Reply, Finish, the
// phone's "stop" command and the rig's result, with fixed static and ephemeral keys.
const RUST = [
  "ce8d3ad1ccb633ec7b70c17814a5c76ecd029685050d344745ba05870e587d598e2ea898c394769b29fced6484389ed5",
  "ac01b2209e86354fb853237b5de0f4fab13c7fcbf433a61c019369617fecf10b2b89b9737fdb563c7d80745ca7c719fc7dc007bd309c67881703d6d83a9ff00b79428c2cb773a7d51b2fba20b7e91d73e9cdf398c1376b8f04500ba415cdbb63",
  "c3e7bbfe5dbab21d5475510589347b18fa969a12c2260be2309d8b5473c548c847b9af42dbb5dd283d3d4d93c4bac6cbc70ed924ee2bd7747447f6f6520d7dd0",
  "47f94ec8b47a373d08ba5db40ca4ca02f7f14a528943a3c7bcfe25b476f79380345d8bb5d310a64ad174412f964314a5611d0e30c285b60fb4",
  "0928006484479b8c528c876570717f8b9c21d99fa53537ac3b56d00f87eeaf9bd88a0aaca3d08616618dabca77ac52360b11e0ddadc9becc8a93",
];

test("Noise XXpsk3 is byte-identical to the Rust relay crate", () => {
  const psk = new Uint8Array(32).fill(5);
  const init = new Handshake(true, { s: keyPairFrom(fill(1)), e: keyPairFrom(fill(2)), psk, prologue: PROLOGUE });
  const resp = new Handshake(false, { s: keyPairFrom(fill(3)), e: keyPairFrom(fill(4)), psk, prologue: PROLOGUE });
  const m1 = init.write();
  assert.equal(toHex(m1), RUST[0]);
  resp.read(m1);
  const m2 = resp.write();
  assert.equal(toHex(m2), RUST[1]);
  init.read(m2);
  const m3 = init.write();
  assert.equal(toHex(m3), RUST[2]);
  resp.read(m3);
  const it = init.finish();
  const rt = resp.finish();
  assert.equal(toHex(it.remoteStatic), toHex(keyPairFrom(fill(3)).publicKey));
  assert.equal(toHex(rt.remoteStatic), toHex(keyPairFrom(fill(1)).publicKey));
  const cmd = new TextEncoder().encode('{"type":"command","id":1,"action":"stop"}');
  const c = it.send.encrypt(new Uint8Array(0), cmd);
  assert.equal(toHex(c), RUST[3]);
  assert.deepEqual(rt.receive.decrypt(new Uint8Array(0), c), cmd);
  assert.throws(() => rt.receive.decrypt(new Uint8Array(0), c), NoiseError, "a replay fails");
  const res = rt.send.encrypt(new Uint8Array(0), new TextEncoder().encode('{"type":"command_result","id":1,"ok":true}'));
  assert.equal(toHex(res), RUST[4]);
  assert.equal(parseMessage(new TextDecoder().decode(it.receive.decrypt(new Uint8Array(0), res))).type, "command_result");
});

test("a wrong pre-shared key fails at the last handshake message", () => {
  const init = new Handshake(true, { s: keyPairFrom(fill(1)), psk: fill(5), prologue: PROLOGUE });
  const resp = new Handshake(false, { s: keyPairFrom(fill(3)), psk: fill(6), prologue: PROLOGUE });
  resp.read(init.write());
  init.read(resp.write());
  assert.throws(() => resp.read(init.write()), NoiseError);
});

test("envelopes and mailboxes match the Rust encoding", () => {
  const env = { from: new Uint8Array(16).fill(1), kind: Kind.Finish, session: 0x0102030405060708n, body: Uint8Array.of(9, 9) };
  const bytes = encodeEnvelope(env);
  assert.equal(toHex(bytes), `${"01".repeat(16)}02080706050403020102000000${"0909"}`);
  assert.deepEqual(decodeEnvelope(bytes), env);
  assert.throws(() => decodeEnvelope(bytes.slice(0, -1)));
  // swanomaly-device-relay `relay_vectors`: mailbox of the Ed25519 key with secret [7; 32].
  assert.equal(toHex(mailboxOf(ed25519.getPublicKey(fill(7)))), "ad330686c2851d1eba9863b122164a95");
});

test("pairing codes, closed messages, pinning and rotation", () => {
  const code = { relay: "wss://relay.swanomaly.example", mailbox: new Uint8Array(16).fill(1), psk: fill(5) };
  assert.deepEqual(parseCode(formatCode(code)), code);
  assert.throws(() => parseCode(formatCode(code).replace("wss://", "http://")));
  assert.throws(() => parseCode("swanomaly-pair:v1:00:11:ws://x"));
  assert.throws(() => parseMessage('{"type":"stats","status":"mining","attempts_per_second":1,"temperatures_c":[],"alerts":[],"balance":5}'));
  assert.throws(() => parseMessage('{"type":"seed","words":"x"}'));
  const peer = peerFromCode(code);
  admit(peer, fill(1));
  admit(peer, fill(1));
  assert.throws(() => admit(peer, fill(2)), /not the paired one/);
  peer.announced = fill(2);
  admit(peer, fill(2));
  assert.deepEqual([peer.pinned, peer.announced], [fill(2), null]);
  assert.ok(!needsRotation({ ...keyPairFrom(fill(1)), created: 0 }, 30 * 86_400 - 1));
  assert.ok(needsRotation({ ...keyPairFrom(fill(1)), created: 0 }, 30 * 86_400));
});

test("the phone's Initiator completes against a responder and seals messages", () => {
  const rigMailbox = new Uint8Array(16).fill(1);
  const phoneMailbox = new Uint8Array(16).fill(2);
  const code = { relay: "ws://relay", mailbox: rigMailbox, psk: fill(5) };
  const peer = peerFromCode(code);
  const phone = new Initiator(phoneMailbox, keyPairFrom(fill(1)), peer);
  const hello = decodeEnvelope(phone.hello);
  assert.equal(hello.kind, Kind.Hello);
  const rig = new Handshake(false, { s: keyPairFrom(fill(3)), psk: code.psk, prologue: PROLOGUE });
  rig.read(hello.body);
  const reply = encodeEnvelope({ from: rigMailbox, kind: Kind.Reply, session: hello.session, body: rig.write() });
  const { session, finish } = phone.finish(decodeEnvelope(reply));
  rig.read(decodeEnvelope(finish).body);
  const t = rig.finish();
  assert.deepEqual(peer.pinned, keyPairFrom(fill(3)).publicKey);
  const sealed = decodeEnvelope(session.seal({ type: "command", id: 2, action: "start" }));
  assert.deepEqual(JSON.parse(new TextDecoder().decode(t.receive.decrypt(new Uint8Array(0), sealed.body))), { type: "command", id: 2, action: "start" });
  assert.equal(fromHex("0a0b").length, 2);
});
