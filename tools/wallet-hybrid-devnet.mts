// Throw-away wallets only (devnet by default; WALLET_NETWORK=mainnet for the rehearsal genesis, tools/wallet-mainnet-rehearsal.sh): drives a wallet that is hybrid by default (ADR 0144 D4) against a real node through the public API,
// with @swanomaly/wallet. The recovery phrase lives in a file of the work directory the caller deletes; it is never printed.
//
//   node tools/wallet-hybrid-devnet.mts init <workdir>                      creates the phrase, prints the two addresses
//   node tools/wallet-hybrid-devnet.mts balance <workdir> <api>             prints both accounts (balance, spendable, nonce)
//   node tools/wallet-hybrid-devnet.mts send <workdir> <api> <hybrid|classical> <to: hybrid|classical|address> <SWNM|all>
//   node tools/wallet-hybrid-devnet.mts forged <workdir> <api>              a hybrid-address payment signed with Ed25519 only: must be refused
//   node tools/wallet-hybrid-devnet.mts wait <api> <tx id> [seconds]        waits until the transaction is in a block
import { chmodSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import {
  CHAIN_ID,
  type Network,
  type AccountKind,
  accountKey,
  decodeAddress,
  minimumFee,
  newRecoveryPhrase,
  signTransfer,
  spenderFor,
  sweepAmount,
  toHex,
  transactionId,
  walletAccounts,
} from "../packages/wallet/src/index.ts";

const [command, ...args] = process.argv.slice(2);
const fail = (message: string): never => {
  console.error(message);
  process.exit(1);
};
const NET = (process.env.WALLET_NETWORK ?? "devnet") as Network;
if (!["devnet", "testnet", "mainnet"].includes(NET)) throw new Error(`WALLET_NETWORK ${NET} is not a network`);
const accountsOf = (dir: string) => walletAccounts(accountKey(readFileSync(join(dir, "phrase"), "utf8").trim(), NET, 0), NET);
type Info = { balance: number; spendable: number; nonce: number; multisig: boolean };
const info = async (api: string, address: string) => (await (await fetch(`${api}/v1/address/${address}`)).json()) as Info;

if (command === "init") {
  const [dir] = args;
  if (!dir) fail("usage: init <workdir>");
  writeFileSync(join(dir!, "phrase"), `${newRecoveryPhrase()}\n`, { mode: 0o600, flag: "wx" });
  chmodSync(join(dir!, "phrase"), 0o600);
  const a = accountsOf(dir!);
  console.log(`hybrid=${a.hybrid.address}`);
  console.log(`classical=${a.classical.address}`);
} else if (command === "balance") {
  const [dir, api] = args;
  const a = accountsOf(dir!);
  for (const kind of ["hybrid", "classical"] as const) {
    const i = await info(api!, a[kind].address);
    console.log(`${kind} balance=${i.balance} spendable=${i.spendable} nonce=${i.nonce}`);
  }
} else if (command === "send") {
  const [dir, api, from, toText, amountText] = args as [string, string, AccountKind, string, string];
  const a = accountsOf(dir);
  const spender = spenderFor(a, from, "none");
  if (!spender) fail("no spender");
  const to = toText === "hybrid" || toText === "classical" ? a[toText].bytes : decodeAddress(toText, NET);
  const acct = await info(api, a[from].address);
  const draft = { chainId: CHAIN_ID[NET], sender: spender!.sender, nonce: BigInt(acct.nonce), to, amount: 0n, memo: new TextEncoder().encode("hybrid by default") };
  const fee = minimumFee(draft, spender!.scheme);
  const amount = amountText === "all" ? sweepAmount(BigInt(acct.spendable), fee) : BigInt(Math.round(Number(amountText) * 1e8));
  if (amount === null || amount <= 0n) fail(`nothing to send (spendable ${acct.spendable}, fee ${fee})`);
  const tx = { ...draft, amount: amount!, fee };
  const raw = signTransfer(tx, spender!.signer);
  const res = await fetch(`${api}/v1/tx`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw: toHex(raw) }) });
  const body = (await res.json()) as { id?: string; error?: string };
  if (!res.ok || body.id !== toHex(transactionId(tx))) fail(`payment refused (${res.status}): ${JSON.stringify(body)}`);
  console.log(`sent from=${from} scheme=${spender!.scheme} bytes=${raw.length} fee=${fee} amount=${amount} id=${body.id}`);
} else if (command === "forged") {
  const [dir, api] = args as [string, string];
  const a = accountsOf(dir);
  // The hybrid address, but only the Ed25519 key signs: the node must refuse it (the address commits to both keys).
  const draft = { chainId: CHAIN_ID[NET], sender: a.hybrid.bytes, nonce: 0n, to: a.classical.bytes, amount: 1n, memo: new Uint8Array() };
  const tx = { ...draft, fee: minimumFee(draft, "ed25519") };
  const res = await fetch(`${api}/v1/tx`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw: toHex(signTransfer(tx, a.classical.keys)) }) });
  if (res.ok) fail("an Ed25519-only payment from a hybrid address was ACCEPTED");
  console.log(`refused status=${res.status} ${JSON.stringify(await res.json().catch(() => ({})))}`);
} else if (command === "wait") {
  const [api, id, seconds = "120"] = args;
  const until = Date.now() + Number(seconds) * 1000;
  for (;;) {
    const res = await fetch(`${api}/v1/tx/${id}`);
    if (res.ok) {
      const t = (await res.json()) as { height: number };
      console.log(`confirmed height=${t.height}`);
      break;
    }
    if (Date.now() > until) fail(`transaction ${id} not in a block after ${seconds} s`);
    await new Promise((r) => setTimeout(r, 500));
  }
} else {
  fail("unknown command");
}
