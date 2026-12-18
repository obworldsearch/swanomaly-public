// Relay connection (ADR 0042): one authenticated WebSocket per device. Works with the WebSocket of
// browsers, React Native and Node 22+.
import { ed25519 } from "@noble/curves/ed25519.js";

import { fromHex, mailboxOf, taggedHash, toHex } from "./protocol.ts";

export interface Watch {
  platform: "apns" | "fcm";
  token: string;
  addresses: string[];
}

type Frame = { challenge: string } | { ready: string } | { ok: string } | { error: string };

/** An authenticated relay connection for the device key `secret` (Ed25519, 32 bytes). */
export class RelayClient {
  readonly mailbox: Uint8Array;
  private readonly queue: Array<Uint8Array | Frame> = [];
  private readonly waiters: Array<(v: Uint8Array | Frame | Error) => void> = [];
  private closed: Error | null = null;

  private readonly ws: WebSocket;

  private constructor(ws: WebSocket, secret: Uint8Array) {
    this.ws = ws;
    this.mailbox = mailboxOf(ed25519.getPublicKey(secret));
  }

  static connect(url: string, secret: Uint8Array, timeoutMs = 10_000): Promise<RelayClient> {
    const ws = new WebSocket(`${url.replace(/\/$/, "")}/v1/relay`);
    ws.binaryType = "arraybuffer";
    const c = new RelayClient(ws, secret);
    ws.onmessage = (ev: MessageEvent) => c.deliver(typeof ev.data === "string" ? (JSON.parse(ev.data) as Frame) : new Uint8Array(ev.data as ArrayBuffer));
    ws.onclose = () => c.fail(new Error("relay closed"));
    ws.onerror = () => c.fail(new Error("relay unreachable"));
    return (async () => {
      const first = await c.next(timeoutMs);
      if (first instanceof Uint8Array || !("challenge" in first)) throw new Error("relay did not send a challenge");
      const pub = ed25519.getPublicKey(secret);
      const sig = ed25519.sign(taggedHash("swanomaly/v1/relay-auth", fromHex(first.challenge, 32)), secret);
      ws.send(JSON.stringify({ auth: { key: toHex(pub), sig: toHex(sig) } }));
      const ready = await c.next(timeoutMs);
      if (ready instanceof Uint8Array || !("ready" in ready) || ready.ready !== toHex(c.mailbox)) throw new Error("relay refused the key");
      return c;
    })();
  }

  private deliver(v: Uint8Array | Frame) {
    const w = this.waiters.shift();
    if (w) w(v);
    else this.queue.push(v);
  }

  private fail(e: Error) {
    this.closed ??= e;
    for (const w of this.waiters.splice(0)) w(e);
  }

  private next(timeoutMs: number): Promise<Uint8Array | Frame> {
    const q = this.queue.shift();
    if (q) return Promise.resolve(q);
    if (this.closed) return Promise.reject(this.closed);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        const i = this.waiters.indexOf(cb);
        if (i >= 0) this.waiters.splice(i, 1);
        reject(new Error("relay timed out"));
      }, timeoutMs);
      const cb = (v: Uint8Array | Frame | Error) => {
        clearTimeout(timer);
        if (v instanceof Error) reject(v);
        else resolve(v);
      };
      this.waiters.push(cb);
    });
  }

  /** Sends a message to a mailbox. */
  send(to: Uint8Array, message: Uint8Array): void {
    const frame = new Uint8Array(16 + message.length);
    frame.set(to, 0);
    frame.set(message, 16);
    this.ws.send(frame);
  }

  /** The next mailbox message; relay errors are thrown, other frames skipped. */
  async receive(timeoutMs = 10_000): Promise<Uint8Array> {
    for (;;) {
      const v = await this.next(timeoutMs);
      if (v instanceof Uint8Array) return v;
      if ("error" in v) throw new Error(`relay: ${v.error}`);
    }
  }

  /** Replaces this device's watched addresses; resolves when the relay confirms. */
  async watch(w: Watch, timeoutMs = 10_000): Promise<void> {
    this.ws.send(JSON.stringify({ watch: w }));
    for (;;) {
      const v = await this.next(timeoutMs);
      if (v instanceof Uint8Array) {
        this.queue.push(v);
        continue;
      }
      if ("ok" in v) return;
      if ("error" in v) throw new Error(`relay: ${v.error}`);
    }
  }

  close(): void {
    this.ws.close();
  }
}
