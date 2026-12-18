// The send flow of the desktop wallet: the same three steps as the web wallet and the mobile app (details, review, sent).
// Money moves only after the review; pure so the rules are unit-tested.
import { parseSwnm, swnm } from "@swanomaly/ui";

import type { AccountKind, Quote } from "./commands.ts";

export type SendStep = "details" | "review" | "sent";
export const SEND_STEPS: ReadonlyArray<{ id: SendStep; label: string }> = [
  { id: "details", label: "Details" },
  { id: "review", label: "Review" },
  { id: "sent", label: "Sent" },
];

/** 1, 2 or 3, for the step indicator. */
export function stepNumber(step: SendStep): number {
  return SEND_STEPS.findIndex((s) => s.id === step) + 1;
}

export const MEMO_MAX_BYTES = 128;

export interface Draft {
  to: string;
  amountText: string;
  memo: string;
}

export interface DraftCheck {
  /** Cygnets, when the amount text is a valid amount. */
  amount: bigint | null;
  /** One message per field, in plain words; empty when the field is fine or untouched. */
  errors: { to?: string; amount?: string; memo?: string };
  /** The details step can move on to the review (the network still checks the address and the fee). */
  ready: boolean;
}

/** Cheap checks before asking the core for a quote. `spendable` is in cygnets, `null` while unknown. */
export function checkDraft(d: Draft, spendable: number | bigint | null): DraftCheck {
  const errors: DraftCheck["errors"] = {};
  const amount = parseSwnm(d.amountText);
  if (d.amountText.trim() && amount === null) errors.amount = "Enter a positive amount with at most 8 decimals.";
  else if (amount !== null && spendable !== null && amount > BigInt(spendable)) errors.amount = "This is more than your spendable balance.";
  if (new TextEncoder().encode(d.memo).length > MEMO_MAX_BYTES) errors.memo = `A memo holds at most ${MEMO_MAX_BYTES} bytes.`;
  if (d.to.trim() && /\s/.test(d.to.trim())) errors.to = "An address has no spaces. Copy it again from its owner.";
  const ready = d.to.trim().length > 0 && amount !== null && !errors.amount && !errors.memo && !errors.to;
  return { amount, errors, ready };
}

export interface ReviewInput {
  from: string;
  kind: AccountKind;
  to: string;
  quote: Quote;
  memo: string;
}

/** The rows of the review step, in the order a person checks them. Amounts come from the core's quote, nothing is recomputed. */
export function reviewRows(r: ReviewInput): Array<{ label: string; value: string; mono?: boolean; strong?: boolean }> {
  const rows: Array<{ label: string; value: string; mono?: boolean; strong?: boolean }> = [
    { label: "From", value: r.from, mono: true },
    { label: "To", value: r.to.trim(), mono: true },
    { label: "Amount", value: swnm(BigInt(r.quote.amount)) },
    { label: "Network fee", value: swnm(BigInt(r.quote.fee)) },
    { label: "Total", value: swnm(BigInt(r.quote.total)), strong: true },
    { label: "Signature", value: r.kind === "hybrid" ? "Hybrid: Ed25519 and ML-DSA-65" : "Ed25519 only (not quantum-resistant)" },
  ];
  if (r.memo) rows.push({ label: "Memo (public)", value: r.memo });
  return rows;
}

export const IRREVERSIBLE = "A payment cannot be reversed once a block includes it. Check the address character by character.";
