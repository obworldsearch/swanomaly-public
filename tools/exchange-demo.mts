// Exchange integration walk-through on a devnet (an internal working paper). Everything an exchange does with the chain, with the
// public API only: deposit addresses, deposit detection with confirmations, a sweep to the hot wallet, a withdrawal, and the refusals an exchange
// must expect. DEVNET ONLY: the customer's wallet is the public devnet faucet key; the keys of the "exchange" are made here and thrown away.
//
//   node tools/exchange-demo.mts [api=http://127.0.0.1:38650] [confirmations=3]
import {
  CHAIN_ID, accountKey, addressBytes, decodeAddress, encodeAddress, hybridAddressBytes, hybridKeyPairFor, keyPairOf, minimumFee, newRecoveryPhrase,
  paymentCost, signTransfer, taggedHash, toHex, transactionId, type Network,
} from "../packages/wallet/src/index.ts";

const API = process.argv[2] ?? "http://127.0.0.1:38650";
const CONFIRMATIONS = Number(process.argv[3] ?? 3); // mainnet: 30 (about 1 hour)
const NET: Network = "devnet";
let failures = 0;
const check = (ok: boolean, text: string) => { console.log(`${ok ? "OK  " : "FAIL"}  ${text}`); if (!ok) failures++; };
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const get = async (path: string) => { const r = await fetch(`${API}${path}`); return { status: r.status, body: await r.json().catch(() => null) as any }; };
const post = async (raw: Uint8Array) => {
  const r = await fetch(`${API}/v1/tx`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw: toHex(raw) }) });
  return { status: r.status, body: await r.json().catch(() => null) as any };
};

// ---- 1. The exchange's keys: one recovery phrase, one hybrid account per customer (HD index), one for the hot wallet.
const phrase = newRecoveryPhrase();
const account = (index: number) => {
  const key = accountKey(phrase, NET, index);
  const keys = hybridKeyPairFor(key);
  const bytes = hybridAddressBytes(keys.ed25519.publicKey, keys.mlDsa.publicKey);
  return { index, keys, bytes, address: encodeAddress(bytes, NET) };
};
const hot = account(0);
const customer = (id: number) => account(1000 + id);
const deposit = customer(42);
console.log(`hot wallet ${hot.address}\ncustomer 42 deposit address ${deposit.address}`);
check(/^dswnm1/.test(deposit.address) && deposit.bytes[0] === 0x01, "a deposit address is Bech32m with the network prefix and the hybrid version byte 0x01");

// ---- 2. A customer pays the deposit address from any wallet (here: the devnet faucet, an Ed25519 account), with a memo.
const faucet = keyPairOf(taggedHash("swanomaly/devnet/key", new Uint8Array([...new TextEncoder().encode("faucet"), 0])));
const faucetBytes = addressBytes(faucet.publicKey);
const faucetAddress = encodeAddress(faucetBytes, NET);
const nonceOf = async (address: string) => BigInt((await get(`/v1/address/${address}`)).body.nonce);
const startHeight = (await get("/v1/status")).body.height as number;
const memoText = "customer-42";
const incoming = { chainId: CHAIN_ID[NET], sender: faucetBytes, nonce: await nonceOf(faucetAddress), to: deposit.bytes, amount: 5n * 100_000_000n, memo: new TextEncoder().encode(memoText) };
const inTx = { ...incoming, fee: minimumFee(incoming) };
const sent = await post(signTransfer(inTx, faucet));
check(sent.status === 200 && sent.body.id === toHex(transactionId(inTx)), `the customer's transfer of 5 SWNM with memo "${memoText}" is accepted (id ${String(sent.body?.id).slice(0, 12)}…)`);

// ---- 3. Deposit detection: walk the blocks from the last height you handled, keep transfers whose recipient is one of your addresses.
interface Seen { id: string; height: number; amount: number; memo: string | null; blockHash: string }
async function scan(from: number, watch: Set<string>): Promise<Seen[]> {
  const out: Seen[] = [];
  const tip = (await get("/v1/status")).body.height as number;
  for (let h = from; h <= tip; h++) {
    const b = (await get(`/v1/blocks/${h}`)).body;
    for (const t of b.transactions) if (t.kind === "transfer" && watch.has(t.recipient)) out.push({ id: t.id, height: h, amount: t.amount, memo: t.memo, blockHash: b.block.hash });
  }
  return out;
}
let seen: Seen | undefined;
// A devnet block can take a few minutes on a slow machine (a debug build, a costly table): wait five, then stop with a clear message.
for (let i = 0; i < 300 && !seen; i++) { seen = (await scan(startHeight, new Set([deposit.address])))[0]; if (!seen) await sleep(1000); }
check(!!seen, `the deposit is found in a block (height ${seen?.height}, amount ${seen?.amount} cygnets)`);
if (!seen) {
  console.log("STOPPED: no block holds the deposit after 5 minutes. Check that the node still produces blocks (GET /v1/status), then run again.");
  process.exit(1);
}
const decodedMemo = seen?.memo ? new TextDecoder().decode(Uint8Array.from(seen.memo.match(/../g)!.map((x) => parseInt(x, 16)))) : "";
check(decodedMemo === memoText, `the memo comes back as hex of the bytes the customer wrote ("${decodedMemo}")`);

// ---- 4. Confirmations: tip - height + 1; credit only at CONFIRMATIONS, and only if the block is still the one you saw (reorg check).
let credited = false;
for (let i = 0; i < 120 && !credited; i++) {
  const tx = (await get(`/v1/tx/${seen!.id}`)).body;
  const tip = (await get("/v1/status")).body.height as number;
  const confirmations = tip - tx.height + 1;
  const sameBlock = (await get(`/v1/blocks/${tx.height}`)).body.block.hash === seen!.blockHash;
  if (!sameBlock) { console.log("      block replaced: a reorganisation, start over from the fork height"); break; }
  if (confirmations >= CONFIRMATIONS) credited = true; else await sleep(1000);
}
check(credited, `the deposit reaches ${CONFIRMATIONS} confirmations in the same block and is credited to customer 42`);

// ---- 5. Sweep: move the deposit to the hot wallet. A payment from a hybrid account costs more bytes, hence more fee: the node's rule, never a typed figure.
const cost = paymentCost("hybrid", CHAIN_ID[NET]);
console.log(`      a payment from a hybrid account: ${cost.bytes} bytes, fee ${cost.fee} cygnets (10 per byte), a memo adds 10 per byte`);
const dep = (await get(`/v1/address/${deposit.address}`)).body;
const sweep = { chainId: CHAIN_ID[NET], sender: deposit.bytes, nonce: BigInt(dep.nonce), to: hot.bytes, amount: BigInt(dep.spendable) - cost.fee, memo: new Uint8Array() };
const sweepTx = { ...sweep, fee: minimumFee(sweep, "hybrid") };
check(sweepTx.fee === cost.fee, "the fee of an empty-memo hybrid payment equals the fee rule applied to this exact transaction");
const swept = await post(signTransfer(sweepTx, deposit.keys));
check(swept.status === 200, `the sweep of the whole deposit (${sweepTx.amount} cygnets after the fee) to the hot wallet is accepted`);

// ---- 6. Withdrawal from the hot wallet to the customer's own wallet. Nonces are strictly sequential: one in-flight transaction per account, or read the nonce again.
// A block holds it soon; how soon is the chain's business, so wait as long as a slow run of blocks can take.
for (let i = 0; i < 300 && BigInt((await get(`/v1/address/${hot.address}`)).body.balance) === 0n; i++) await sleep(1000);
const hotAcc = (await get(`/v1/address/${hot.address}`)).body;
check(BigInt(hotAcc.balance) === sweepTx.amount, `the hot wallet holds the swept amount (${hotAcc.balance} cygnets)`);
const out = { chainId: CHAIN_ID[NET], sender: hot.bytes, nonce: BigInt(hotAcc.nonce), to: faucetBytes, amount: 100_000_000n, memo: new TextEncoder().encode("withdrawal-9001") };
const outTx = { ...out, fee: minimumFee(out, "hybrid") };
const wd = await post(signTransfer(outTx, hot.keys));
check(wd.status === 200 && wd.body.id === toHex(transactionId(outTx)), `a withdrawal of 1 SWNM is accepted, id ${String(wd.body?.id).slice(0, 12)}…`);

// ---- 7. What the node refuses, so the exchange handles it: a replayed nonce, a too-long memo, an unsigned fee shortfall, a wrong-network address.
const replay = await post(signTransfer(outTx, hot.keys));
check(replay.status >= 400, `the same nonce again is refused (${replay.status}: ${JSON.stringify(replay.body).slice(0, 80)})`);
const longMemo = { ...out, nonce: BigInt(hotAcc.nonce) + 1n, amount: 1n, memo: new Uint8Array(65).fill(97) };
let longRefused = "";
try { minimumFee(longMemo, "hybrid"); } catch (e) { longRefused = (e as Error).message; }
check(/at most 64 bytes/.test(longRefused), `a 65-byte memo is refused by the library before anything is signed ("${longRefused}"): the node's limit is the same`);
const cheap = { ...out, nonce: BigInt(hotAcc.nonce) + 1n, amount: 1n, memo: new Uint8Array() };
const cheapRes = await post(signTransfer({ ...cheap, fee: minimumFee(cheap, "hybrid") - 1n }, hot.keys));
check(cheapRes.status >= 400, `a fee one cygnet under the rule is refused (${cheapRes.status}: ${JSON.stringify(cheapRes.body).slice(0, 80)})`);
let wrongNet = false; try { decodeAddress(encodeAddress(hot.bytes, "mainnet"), NET); } catch { wrongNet = true; }
check(wrongNet, "an address of another network does not decode here (validate before you accept a withdrawal address)");
let badSum = false; try { decodeAddress(hot.address.slice(0, -1) + (hot.address.endsWith("q") ? "p" : "q"), NET); } catch { badSum = true; }
check(badSum, "an address with one wrong character fails the checksum");

console.log(failures === 0 ? "ALL PASSED" : `${failures} FAILED`);
process.exit(failures === 0 ? 0 : 1);
