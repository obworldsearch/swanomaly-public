// Pairing is offered on test builds only: no released program on the mining computer can show a pairing code yet.
// Paired rigs (§17.4, ADR 0042): one relay connection for the phone, one Noise session per rig.
// The phone's relay key, its Noise key and each rig's pairing (pre-shared key, pinned key) are kept
// in secure storage; statistics live in memory only.
import {
  Initiator,
  Kind,
  type NoiseKey,
  type Peer,
  RelayClient,
  type RigMessage,
  type Session,
  decodeEnvelope,
  fromHex,
  needsRotation,
  newNoiseKey,
  parseCode,
  peerFromCode,
  toHex,
} from "@swanomaly/pairing";

import { kv } from "./platform.ts";

export interface SavedRig {
  name: string;
  relay: string;
  mailbox: string;
  psk: string;
  pinned: string | null;
}

export interface RigView {
  name: string;
  mailbox: string;
  state: "connecting" | "online" | "offline" | "refused";
  stats: Extract<RigMessage, { type: "stats" }> | null;
  lastSeen: number | null;
  note: string | null;
}

interface Device {
  relayKey: string;
  noise: { privateKey: string; publicKey: string; created: number };
}

const now = () => Math.floor(Date.now() / 1000);

async function device(): Promise<{ relayKey: Uint8Array; noise: NoiseKey }> {
  const raw = await kv.get("device");
  if (raw) {
    const d = JSON.parse(raw) as Device;
    return { relayKey: fromHex(d.relayKey), noise: { privateKey: fromHex(d.noise.privateKey), publicKey: fromHex(d.noise.publicKey), created: d.noise.created } };
  }
  const relayKey = crypto.getRandomValues(new Uint8Array(32));
  const noise = newNoiseKey(now());
  const d: Device = { relayKey: toHex(relayKey), noise: { privateKey: toHex(noise.privateKey), publicKey: toHex(noise.publicKey), created: noise.created } };
  await kv.set("device", JSON.stringify(d));
  return { relayKey, noise };
}

const toPeer = (r: SavedRig): Peer => ({ mailbox: fromHex(r.mailbox, 16), psk: fromHex(r.psk, 32), pinned: r.pinned ? fromHex(r.pinned, 32) : null, announced: null });

/** Keeps the phone's rigs connected and reports their state to `onChange`. */
export class RigHub {
  private rigs: SavedRig[] = [];
  private views = new Map<string, RigView>();
  private sessions = new Map<string, Session>();
  /** The record each live session pins the rig's key in, once a message of the rig has opened (review F3). */
  private peers = new Map<string, Peer>();
  private clients = new Map<string, RelayClient>();
  private nextId = 1;
  private stopped = false;
  private readonly onChange: (rigs: RigView[]) => void;

  constructor(onChange: (rigs: RigView[]) => void) {
    this.onChange = onChange;
  }

  private emit() {
    this.onChange(this.rigs.map((r) => this.views.get(r.mailbox)!).filter(Boolean));
  }

  private update(mailbox: string, patch: Partial<RigView>) {
    const v = this.views.get(mailbox);
    if (v) this.views.set(mailbox, { ...v, ...patch });
    this.emit();
  }

  async start(): Promise<void> {
    this.rigs = JSON.parse((await kv.get("rigs")) ?? "[]") as SavedRig[];
    for (const r of this.rigs) this.views.set(r.mailbox, { name: r.name, mailbox: r.mailbox, state: "connecting", stats: null, lastSeen: null, note: null });
    this.emit();
    for (const r of this.rigs) void this.connect(r);
  }

  stop() {
    this.stopped = true;
    for (const c of this.clients.values()) c.close();
  }

  private async save() {
    await kv.set("rigs", JSON.stringify(this.rigs));
  }

  /** Pairs a rig from its code; resolves once the handshake succeeded. */
  async pair(code: string, name: string): Promise<void> {
    const c = parseCode(code);
    const rig: SavedRig = { name: name.trim() || `Rig ${this.rigs.length + 1}`, relay: c.relay, mailbox: toHex(c.mailbox), psk: toHex(c.psk), pinned: null };
    if (this.rigs.some((r) => r.mailbox === rig.mailbox)) throw new Error("this rig is already paired");
    this.views.set(rig.mailbox, { name: rig.name, mailbox: rig.mailbox, state: "connecting", stats: null, lastSeen: null, note: null });
    this.rigs.push(rig);
    try {
      await this.handshake(rig, peerFromCode(c));
    } catch (e) {
      this.rigs = this.rigs.filter((r) => r !== rig);
      this.views.delete(rig.mailbox);
      this.emit();
      throw e;
    }
    await this.save();
    this.emit();
  }

  async remove(mailbox: string): Promise<void> {
    this.rigs = this.rigs.filter((r) => r.mailbox !== mailbox);
    this.views.delete(mailbox);
    this.sessions.delete(mailbox);
    await this.save();
    this.emit();
  }

  private async client(relay: string): Promise<RelayClient> {
    const existing = this.clients.get(relay);
    if (existing) return existing;
    const { relayKey } = await device();
    const c = await RelayClient.connect(relay, relayKey);
    this.clients.set(relay, c);
    void this.pump(relay, c);
    return c;
  }

  private waiting = new Map<string, (env: ReturnType<typeof decodeEnvelope>) => void>();

  /** Reads the relay: handshake replies go to their waiter, data to the rig's session. */
  private async pump(relay: string, c: RelayClient) {
    while (!this.stopped) {
      let bytes: Uint8Array;
      try {
        bytes = await c.receive(60_000);
      } catch (e) {
        if (String(e).includes("timed out")) continue;
        this.clients.delete(relay);
        for (const r of this.rigs.filter((x) => x.relay === relay)) this.update(r.mailbox, { state: "offline", note: String(e) });
        return;
      }
      let env;
      try {
        env = decodeEnvelope(bytes);
      } catch {
        continue;
      }
      const from = toHex(env.from);
      if (env.kind === Kind.Reply) {
        this.waiting.get(`${from}:${env.session}`)?.(env);
        continue;
      }
      const s = this.sessions.get(from);
      if (env.kind !== Kind.Data || !s) continue;
      try {
        const m = s.open(env);
        const record = this.peers.get(from);
        const rig = this.rigs.find((x) => x.mailbox === from);
        if (record?.pinned && rig && rig.pinned !== toHex(record.pinned)) {
          rig.pinned = toHex(record.pinned);
          void this.save();
        }
        if (m.type === "stats") this.update(from, { state: "online", stats: m, lastSeen: Date.now() });
        else if (m.type === "command_result") this.update(from, { note: m.ok ? "Command carried out" : "The rig refused the command" });
        else if (m.type === "block_found") this.update(from, { note: `Block ${m.height.toLocaleString("en-US")} found` });
      } catch {
        // A message that does not decrypt or parse is dropped.
      }
    }
  }

  private async handshake(rig: SavedRig, peer: Peer): Promise<void> {
    const c = await this.client(rig.relay);
    let { noise } = await device();
    if (needsRotation(noise, now())) {
      // Rotation (ADR 0017): a fresh key is announced to every rig in its current session first.
      const fresh = newNoiseKey(now());
      for (const [mailbox, s] of this.sessions) c.send(fromHex(mailbox, 16), s.seal({ type: "rotate", static_key: toHex(fresh.publicKey) }));
      const d = JSON.parse((await kv.get("device")) ?? "{}") as Device;
      d.noise = { privateKey: toHex(fresh.privateKey), publicKey: toHex(fresh.publicKey), created: fresh.created };
      await kv.set("device", JSON.stringify(d));
      noise = fresh;
    }
    const init = new Initiator(c.mailbox, noise, peer);
    const reply = new Promise<ReturnType<typeof decodeEnvelope>>((resolve, reject) => {
      const key = `${rig.mailbox}:${init.session}`;
      const t = setTimeout(() => {
        this.waiting.delete(key);
        reject(new Error("the rig did not answer (is it online, and is the code current?)"));
      }, 15_000);
      this.waiting.set(key, (env) => {
        clearTimeout(t);
        this.waiting.delete(key);
        resolve(env);
      });
    });
    c.send(peer.mailbox, init.hello);
    const { session, finish } = init.finish(await reply);
    c.send(peer.mailbox, finish);
    this.peers.set(rig.mailbox, peer);
    this.sessions.set(rig.mailbox, session);
    this.update(rig.mailbox, { state: "online", note: null });
  }

  private async connect(rig: SavedRig) {
    try {
      await this.handshake(rig, toPeer(rig));
      await this.save();
    } catch (e) {
      this.update(rig.mailbox, { state: String(e).includes("not the paired one") ? "refused" : "offline", note: e instanceof Error ? e.message : String(e) });
    }
  }

  async reconnect(mailbox: string) {
    const r = this.rigs.find((x) => x.mailbox === mailbox);
    if (r) {
      this.update(mailbox, { state: "connecting", note: null });
      await this.connect(r);
    }
  }

  /** Sends start or stop to a rig. */
  async command(mailbox: string, action: "start" | "stop"): Promise<void> {
    const s = this.sessions.get(mailbox);
    const r = this.rigs.find((x) => x.mailbox === mailbox);
    if (!s || !r) throw new Error("the rig is not connected");
    const c = await this.client(r.relay);
    c.send(fromHex(mailbox, 16), s.seal({ type: "command", id: this.nextId++, action }));
    this.update(mailbox, { note: `Sent ${action}…` });
  }
}

/** Whether this build offers to pair a mining computer. No released desktop app or miner shows a pairing code yet. */
export const pairingOffered = (network: string): boolean => network === "devnet";
