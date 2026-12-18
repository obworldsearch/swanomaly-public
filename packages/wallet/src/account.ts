// The two accounts of one recovery phrase (ADR 0134, ADR 0144 D4).
//
// A wallet derives ONE Ed25519 key per account index. From it:
//   - the HYBRID account (primary): address version 0x01, the hash of the Ed25519 key and the ML-DSA-65
//     key together. It signs every payment with both keys; both must verify.
//   - the CLASSICAL account (advanced): address version 0x00, the hash of the Ed25519 key alone. It is
//     what wallets created before the hybrid default used, so funds on it are never hidden: the wallet
//     shows both balances, and the classical account can be moved to the hybrid one by a payment, or
//     converted in place (conversion.ts).
// Nothing here changes a consensus rule: both address versions and both signature schemes exist already.
import { type Network, ADDRESS_VERSION_HYBRID, addressBytes, encodeAddress, hybridAddressBytes } from "./address.ts";
import type { ConversionPhase } from "./conversion.ts";
import { type HybridKeyPair, hybridKeyPairFor } from "./hybrid.ts";
import type { KeyPair } from "./keys.ts";
import { type Scheme, type Signer, type Transfer, BASE_FEE_PER_BYTE, minimumFee } from "./transaction.ts";

export type AccountKind = "hybrid" | "classical";

/** The accounts of one key: hybrid first (the primary address), classical second (advanced). */
export interface WalletAccounts {
  network: Network;
  hybrid: { kind: "hybrid"; address: string; bytes: Uint8Array; keys: HybridKeyPair };
  classical: { kind: "classical"; address: string; bytes: Uint8Array; keys: KeyPair };
}

/** Both accounts of an unlocked session's key (the ML-DSA key is derived once and shared, see `wipeKeys`). */
export function walletAccounts(key: KeyPair, network: Network): WalletAccounts {
  const keys = hybridKeyPairFor(key);
  const hybridBytes = hybridAddressBytes(keys.ed25519.publicKey, keys.mlDsa.publicKey);
  const classicalBytes = addressBytes(key.publicKey);
  return {
    network,
    hybrid: { kind: "hybrid", address: encodeAddress(hybridBytes, network), bytes: hybridBytes, keys },
    classical: { kind: "classical", address: encodeAddress(classicalBytes, network), bytes: classicalBytes, keys: key },
  };
}

/** The primary (hybrid) address text of a key. */
export function primaryAddress(key: KeyPair, network: Network): string {
  return walletAccounts(key, network).hybrid.address;
}

/** Which kind an address is, from its version byte. */
export function addressKind(bytes: Uint8Array): AccountKind {
  return bytes[0] === ADDRESS_VERSION_HYBRID ? "hybrid" : "classical";
}

/** Who signs a payment from an account, and with which scheme. */
export interface Spender {
  kind: AccountKind;
  sender: Uint8Array;
  signer: Signer;
  scheme: Scheme;
}

/**
 * The spender of an account. The hybrid account always signs with the hybrid key. The classical account signs
 * with its Ed25519 key, or with the hybrid key once converted in place; between the two conversion steps
 * nothing can sign (`null`: finish the conversion first).
 */
export function spenderFor(accounts: WalletAccounts, from: AccountKind, phase: ConversionPhase): Spender | null {
  if (from === "hybrid") return { kind: "hybrid", sender: accounts.hybrid.bytes, signer: accounts.hybrid.keys, scheme: "hybrid" };
  if (phase === "created") return null;
  return phase === "hybrid"
    ? { kind: "classical", sender: accounts.classical.bytes, signer: accounts.hybrid.keys, scheme: "hybrid" }
    : { kind: "classical", sender: accounts.classical.bytes, signer: accounts.classical.keys, scheme: "ed25519" };
}

/** Size and network fee of a payment with an empty memo, from the node's fee rule (10 cygnets per byte of the signed transaction). */
export function paymentCost(scheme: Scheme, chainId: number): { bytes: number; fee: bigint } {
  const zero = new Uint8Array(21);
  const draft: Omit<Transfer, "fee"> = { chainId, sender: zero, nonce: 0n, to: zero, amount: 0n, memo: new Uint8Array() };
  const fee = minimumFee(draft, scheme);
  return { bytes: Number(fee / BASE_FEE_PER_BYTE), fee };
}

/** The amount that empties an account: its spendable balance minus the fee; `null` when the fee alone is more. */
export function sweepAmount(spendable: bigint, fee: bigint): bigint | null {
  return spendable > fee ? spendable - fee : null;
}

/** "5.4 KB" of a size in bytes (decimal kilobytes, one decimal). */
export function kilobytes(bytes: number): string {
  return `${(bytes / 1000).toFixed(1)} KB`;
}

/**
 * The one plain sentence every wallet shows about the hybrid address: what it is and what it costs.
 * `feeText` is the formatted fee derived from the fee rule (see `paymentCost`), never a typed figure.
 */
export function hybridExplanation(cost: { bytes: number }, feeText: string): string {
  return `Hybrid means every payment is signed with two keys, Ed25519 and the quantum-resistant ML-DSA-65, and both must be valid, so your funds stay safe even if a future quantum computer breaks one of them; the price is size: a payment is about ${kilobytes(cost.bytes)}, so its network fee is about ${feeText}.`;
}
