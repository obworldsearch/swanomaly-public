import { addressBytes } from "./address.ts";
import type { HybridKeyPair } from "./hybrid.ts";
import type { KeyPair } from "./keys.ts";
import { conversionPolicies, minimumPolicyChangeFee, policyChangeId, signPolicyChange } from "./multisig.ts";
import { toHex } from "./transaction.ts";

// Where an account is in the conversion to a hybrid key (ADR 0134), from what the public API shows:
// whether the account has a multisig policy, and the kinds of the transactions it sent.
//
//   none     no policy: an ordinary Ed25519 account, signs with its Ed25519 key.
//   created  the 2-of-2 policy exists but the 1-of-1 update has not been sent: the account needs both
//            keys to move, so the wallet must finish the conversion before any payment.
//   hybrid   the last policy change is the update (or the history is too short to show it): the hybrid
//            key alone signs.
export type ConversionPhase = "none" | "created" | "hybrid";

/** `sent` are the account's own transactions; their nonces order them. */
export function conversionPhase(multisig: boolean, sent: readonly { kind: string; nonce: number }[]): ConversionPhase {
  if (!multisig) return "none";
  const latest = [...sent]
    .filter((t) => t.kind === "multisig_create" || t.kind === "multisig_update")
    .sort((a, b) => b.nonce - a.nonce)[0];
  return latest?.kind === "multisig_create" ? "created" : "hybrid";
}

/** What the conversion needs from the network; the web and mobile wallets give it their own transport. */
export interface ConversionIo {
  account(): Promise<{ nonce: number; spendable: number; multisig: boolean }>;
  /** The account's own transactions (kind and nonce). */
  history(): Promise<readonly { kind: string; nonce: number }[]>;
  broadcast(raw: string): Promise<{ id: string }>;
  wait(milliseconds: number): Promise<void>;
  now(): number;
}

export interface ConversionParams {
  chainId: number;
  own: KeyPair;
  hybrid: HybridKeyPair;
  io: ConversionIo;
  /** The next nonce this session already used but the chain may not show yet (0 when none). */
  pendingNonce(): number;
  setPendingNonce(nonce: number): void;
  onStatus(text: string): void;
  /** How long to wait for a block to include a transaction. */
  timeoutSeconds?: number;
}

/** The network fee of each of the two conversion transactions (cygnets). */
export function conversionFees(chainId: number, own: KeyPair, hybrid: HybridKeyPair): { create: bigint; update: bigint } {
  const sender = addressBytes(own.publicKey);
  const policies = conversionPolicies(own, hybrid);
  const fee = (kind: "create" | "update") =>
    minimumPolicyChangeFee({ chainId, sender, nonce: 0n, kind, policy: policies[kind] }, ["ed25519", "hybrid"]);
  return { create: fee("create"), update: fee("update") };
}

/**
 * Converts an Ed25519 account to a hybrid key in two transactions, without changing its address
 * (ADR 0134). Resumable: if the first transaction is already in the chain it sends the second only.
 * The second is sent only once a block has included the first (the node refuses an update of an
 * account that has no policy yet).
 */
export async function runConversion(p: ConversionParams): Promise<void> {
  const sender = addressBytes(p.own.publicKey);
  const policies = conversionPolicies(p.own, p.hybrid);
  const fees = conversionFees(p.chainId, p.own, p.hybrid);
  const timeout = (p.timeoutSeconds ?? 600) * 1_000;
  const waitFor = async (done: (a: { nonce: number; multisig: boolean }) => boolean) => {
    const until = p.io.now() + timeout;
    for (;;) {
      const a = await p.io.account();
      if (done(a)) return a;
      if (p.io.now() > until) throw new Error("no block included the transaction in time; try again later");
      await p.io.wait(3_000);
    }
  };
  const send = async (kind: "create" | "update", nonce: number) => {
    const tx = { chainId: p.chainId, sender, nonce: BigInt(nonce), fee: fees[kind], kind, policy: policies[kind] };
    const raw = toHex(signPolicyChange(tx, [{ index: 0, signer: p.own }, { index: 1, signer: p.hybrid }]));
    const res = await p.io.broadcast(raw);
    if (res.id !== toHex(policyChangeId(tx))) throw new Error("the node returned another transaction id");
    p.setPendingNonce(nonce + 1);
  };

  const first = await p.io.account();
  const phase = conversionPhase(first.multisig, await p.io.history());
  if (phase === "hybrid") return;
  const needed = phase === "none" ? fees.create + fees.update : fees.update;
  if (BigInt(first.spendable) < needed) throw new Error("not enough spendable balance for the network fees");
  let current = first;
  if (phase === "none") {
    p.onStatus("Step 1 of 2: sending the first transaction…");
    await send("create", Math.max(first.nonce, p.pendingNonce()));
    p.onStatus("Step 1 of 2 sent. Waiting for a block to include it…");
    current = await waitFor((a) => a.multisig);
  }
  p.onStatus("Step 2 of 2: sending the second transaction…");
  const nonce = Math.max(current.nonce, p.pendingNonce());
  await send("update", nonce);
  p.onStatus("Step 2 of 2 sent. Waiting for a block to include it…");
  await waitFor((a) => a.nonce > nonce);
  p.onStatus("Done: your account is protected by a hybrid key.");
}
