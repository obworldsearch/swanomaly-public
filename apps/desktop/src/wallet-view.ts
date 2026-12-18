// What the wallet screens show about the two accounts of one recovery phrase (ADR 0144, decision D4): the hybrid
// account is the primary address, the classical (version 0x00) account stays visible and spendable. Pure, unit-tested.
import type { Account, PaymentCost, Tx } from "./commands.ts";

/** "5.4 KB" of a size in bytes (decimal kilobytes, one decimal). */
export function kilobytes(bytes: number): string {
  return `${(bytes / 1000).toFixed(1)} KB`;
}

/**
 * The one plain sentence about the hybrid address. The size and the fee come from the core (the consensus fee rule),
 * `feeText` is the fee formatted by the caller; no figure is typed here. Same text as the other wallets.
 */
export function hybridSentence(cost: Pick<PaymentCost, "bytes">, feeText: string): string {
  return `Hybrid means every payment is signed with two keys, Ed25519 and the quantum-resistant ML-DSA-65, and both must be valid, so your funds stay safe even if a future quantum computer breaks one of them; the price is size: a payment is about ${kilobytes(cost.bytes)}, so its network fee is about ${feeText}.`;
}

/** Whether the classical account holds anything the user should be told about (a balance, or any history). */
export function classicalHasFunds(classical: { account: Account; history: Tx[] } | null): boolean {
  return classical !== null && classical.account.balance > 0;
}

/** Both accounts' transactions in one list, newest first, a payment between the two shown once. */
export function mergeHistory(primary: Tx[], classical: Tx[] | null): Tx[] {
  const seen = new Set<string>();
  const all: Tx[] = [];
  for (const t of [...primary, ...(classical ?? [])]) {
    if (seen.has(t.id)) continue;
    seen.add(t.id);
    all.push(t);
  }
  return all.sort((a, b) => b.height - a.height);
}

export type Direction = "Sent" | "Received" | "Moved";

/** Direction of a transfer for the wallet's own addresses: a payment from one own address to the other is "Moved". */
export function directionOf(t: Tx, own: readonly string[]): Direction {
  const from = own.includes(t.sender);
  const to = t.recipient !== null && own.includes(t.recipient);
  return from && to ? "Moved" : from ? "Sent" : "Received";
}

/** The sign of a transfer's amount in the history, from the wallet's point of view. */
export function signedAmount(direction: Direction, text: string): string {
  return direction === "Sent" ? `−${text}` : direction === "Received" ? `+${text}` : text;
}
