// Devnet only: pays SWNM from the devnet faucet (a key derived from the public devnet seed, §19.1) to
// an address, signing with @swanomaly/wallet and broadcasting through the public API, so the TypeScript
// encoding and signature are checked against a real node.
//
//   node tools/wallet-devnet-fund.mts <daur1… address> <SWNM> [api=http://127.0.0.1:38550]
import { CHAIN_ID, addressBytes, addressOf, decodeAddress, keyPairOf, minimumFee, signTransfer, taggedHash, toHex, transactionId } from "../packages/wallet/src/index.ts";

const [to, swnmText, api = "http://127.0.0.1:38550"] = process.argv.slice(2);
if (!to || !swnmText || !/^\d+$/.test(swnmText)) {
  console.error("usage: wallet-devnet-fund.mts <daur1… address> <whole SWNM> [api]");
  process.exit(2);
}

// swanomaly-node devnet.rs: derived_key("faucet", 0) = tagged_hash("swanomaly/devnet/key", "faucet" || [0]).
const faucet = keyPairOf(taggedHash("swanomaly/devnet/key", new Uint8Array([...new TextEncoder().encode("faucet"), 0])));
const from = addressOf(faucet.publicKey, "devnet");
const acct = (await (await fetch(`${api}/v1/address/${from}`)).json()) as { nonce: number; balance: number };
const draft = {
  chainId: CHAIN_ID.devnet,
  sender: addressBytes(faucet.publicKey),
  nonce: BigInt(acct.nonce),
  to: decodeAddress(to, "devnet"),
  amount: BigInt(swnmText) * 100_000_000n,
  memo: new TextEncoder().encode("devnet faucet"),
};
const tx = { ...draft, fee: minimumFee(draft) };
const res = await fetch(`${api}/v1/tx`, {
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ raw: toHex(signTransfer(tx, faucet)) }),
});
const body = (await res.json()) as { id?: string; error?: string };
if (!res.ok || body.id !== toHex(transactionId(tx))) {
  console.error(`faucet transfer refused (${res.status}):`, body);
  process.exit(1);
}
console.log(`faucet ${from} -> ${to}: ${swnmText} SWNM, fee ${tx.fee} cygnets, tx ${body.id}`);
