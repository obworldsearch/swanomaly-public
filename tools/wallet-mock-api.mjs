// A mock of the public API for the wallet screenshots (web and mobile): a hybrid account and a classical account with a balance and
// some history, payments accepted with their real transaction id, and switches for slow, offline, empty and refused.
// Used by tools/wallet-web-shots.mjs and tools/wallet-mobile-shots.mjs; listens on 127.0.0.1:38550 while imported.
import { createServer } from "node:http";

import { accountKey, encodeAddress, taggedHash, walletAccounts } from "../packages/wallet/src/index.ts";

export const PHRASE = `${"abandon ".repeat(23)}art`; // public test phrase, devnet only
export const PASSWORD = "design-review-vault";
export const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
export const OTHER = encodeAddress(new Uint8Array([1, ...Array.from({ length: 20 }, (_, i) => (i * 37 + 11) & 255)]), "devnet");
export const OTHER_CLASSICAL = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
export const hex = (c) => c.repeat(64);

// ---- mock public API ---------------------------------------------------------------------------------------------
export const mock = { down: false, empty: false, delay: 0, fail: false, confirmDelay: 3_000, tip: 820 };
const H = accounts.hybrid.address;
const C = accounts.classical.address;
const fresh = () => ({
  acct: {
    [H]: { address: H, balance: 1_250_000_000, spendable: 1_250_000_000, nonce: 2, multisig: false },
    [C]: { address: C, balance: 300_000_000, spendable: 300_000_000, nonce: 1, multisig: false },
  },
  txs: {
    [H]: [
      { id: hex("b"), height: 806, sender: OTHER, nonce: 7, fee: 54390, kind: "transfer", recipient: H, amount: 500_000_000, memo: "Invoice 2026-114" },
      { id: hex("c"), height: 814, sender: H, nonce: 1, fee: 54390, kind: "transfer", recipient: OTHER_CLASSICAL, amount: 50_000_000, memo: null },
      { id: hex("d"), height: 819, sender: OTHER_CLASSICAL, nonce: 3, fee: 1780, kind: "transfer", recipient: H, amount: 1_100_000_000, memo: null },
    ],
    [C]: [{ id: hex("a"), height: 812, sender: OTHER_CLASSICAL, nonce: 4, fee: 1780, kind: "transfer", recipient: C, amount: 300_000_000, memo: null }],
  },
});
let data = fresh();
const body = (v) => JSON.stringify(v);
export const api = createServer((rq, rs) => {
  const url = rq.url ?? "";
  const respond = (code, v) => {
    rs.statusCode = code;
    rs.setHeader("content-type", "application/json");
    rs.end(body(v));
  };
  const go = () => {
    if (mock.down) return respond(502, { error: "the network is unreachable" });
    let m;
    if (rq.method === "POST" && url === "/v1/tx") {
      const chunks = [];
      rq.on("data", (c) => chunks.push(c));
      rq.on("end", () => {
        if (mock.fail) return respond(422, { error: "fee too low" });
        const raw = Buffer.from(JSON.parse(Buffer.concat(chunks).toString()).raw, "hex");
        const memoLen = raw.readUInt32LE(71);
        const unsigned = raw.subarray(0, 75 + memoLen);
        const id = Buffer.from(taggedHash("swanomaly/v1/tx", unsigned)).toString("hex");
        const sender = encodeAddress(raw.subarray(4, 25), "devnet");
        const to = encodeAddress(raw.subarray(42, 63), "devnet");
        const amount = Number(raw.readBigUInt64LE(63));
        const fee = Number(raw.readBigUInt64LE(33));
        const nonce = Number(raw.readBigUInt64LE(25));
        setTimeout(() => {
          mock.tip += 1;
          const tx = { id, height: mock.tip, sender, nonce, fee, kind: "transfer", recipient: to, amount, memo: memoLen ? raw.subarray(75, 75 + memoLen).toString() : null };
          for (const a of new Set([sender, to])) if (data.acct[a]) data.txs[a] = [tx, ...data.txs[a]];
          if (data.acct[sender]) {
            data.acct[sender].balance -= amount + fee;
            data.acct[sender].spendable -= amount + fee;
            data.acct[sender].nonce = nonce + 1;
          }
          if (data.acct[to]) {
            data.acct[to].balance += amount;
            data.acct[to].spendable += amount;
          }
        }, mock.confirmDelay);
        respond(200, { id });
      });
      return;
    }
    if (url === "/v1/status") return respond(200, { height: mock.tip, hash: hex("e") });
    if ((m = /^\/v1\/blocks\?limit=(\d+)/.exec(url))) {
      const n = Math.min(Number(m[1]), 15);
      return respond(200, Array.from({ length: n }, (_, i) => ({ height: mock.tip - i, hash: "e1a4f09c7b3d5826".repeat(4).slice(0, 62) + (10 + i), timestamp: Math.floor(Date.now() / 1000) - i * 3, table_id: (mock.tip - i) % 7, miner: H, difficulty_bits: "20" })));
    }
    if ((m = /^\/v1\/address\/([a-z0-9]+)\/rewards/.exec(url))) {
      return respond(200, { blocks: mock.empty ? [] : [816, 811, 804].map((h, i) => ({ height: h, hash: "5c2e8b1fa7d94063".repeat(4).slice(0, 62) + (20 + i), timestamp: Math.floor(Date.now() / 1000) - (mock.tip - h) * 3, table_id: h % 7, reward: 5_000_000_000 })), shares: mock.empty ? [] : [{ height: 818, timestamp: Math.floor(Date.now() / 1000) - (mock.tip - 818) * 3, shares: 2, amount: 120_000_000 }] });
    }
    if ((m = /^\/v1\/blocks\/(\d+)/.exec(url))) {
      const h = Number(m[1]);
      return respond(200, { block: { height: h, hash: hex("f"), timestamp: Math.floor(Date.now() / 1000) - (mock.tip - h) * 3, confirmations: mock.tip - h + 1 }, transactions: [] });
    }
    if ((m = /^\/v1\/address\/([a-z0-9]+)(\/txs)?/.exec(url))) {
      // An address the chain has never seen: an empty account, as the node answers.
      data.acct[m[1]] ??= { address: m[1], balance: 0, spendable: 0, nonce: 0, multisig: false };
      data.txs[m[1]] ??= [];
      if (mock.empty) return respond(200, m[2] ? [] : { ...data.acct[m[1]], balance: 0, spendable: 0, nonce: 0 });
      return respond(200, m[2] ? data.txs[m[1]] : data.acct[m[1]]);
    }
    respond(404, { error: "not found" });
  };
  if (mock.delay) setTimeout(go, mock.delay);
  else go();
}).listen(Number(process.env.MOCK_PORT ?? 38550), "127.0.0.1");
export const reset = (over = {}) => {
  Object.assign(mock, { down: false, empty: false, delay: 0, fail: false, confirmDelay: 3_000, tip: 820 }, over);
  data = fresh();
};

