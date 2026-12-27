// Pure helpers of the send flow and the activity list, shared by the web and mobile wallets (premium redesign, phase 4b).
// Nothing here signs, derives or changes a rule: it checks what a person typed, chunks an address for reading, and names
// a transaction from the wallet's point of view. Display text that depends on a formatter stays in the apps.
import { type AccountKind, addressKind } from "./account.ts";
import { type Network, HRP, decodeAddress } from "./address.ts";

/* ---------- Recipient ---------- */

/** The address text of a pasted or scanned value: `swanomaly:` links, spaces, groups and capitals are accepted. */
export function normalizeAddress(text: string): string {
  return text
    .trim()
    .replace(/^swanomaly:/i, "")
    .replace(/\?.*$/, "")
    .replace(/[\s ·]+/g, "")
    .toLowerCase();
}

/** Characters of a complete address on a network: the prefix with its separator, 34 data characters and 6 of checksum. */
export function addressLength(network: Network): number {
  return HRP[network].length + 1 + 40;
}

export type RecipientCheck =
  | { state: "empty" }
  | { state: "invalid"; message: string }
  | { state: "ok"; address: string; kind: AccountKind; bytes: Uint8Array };

const invalid = (message: string): RecipientCheck => ({ state: "invalid", message });

/**
 * Checks a recipient for this wallet's network. Both address versions are valid recipients: a hybrid address
 * (version 0x01, quantum-resistant) and a classical one (version 0x00). Every message says what is wrong and what to do.
 */
export function checkRecipient(text: string, network: Network): RecipientCheck {
  const t = normalizeAddress(text);
  if (t === "") return { state: "empty" };
  const prefix = `${HRP[network]}1`;
  if (!t.startsWith(prefix)) {
    const other = (Object.keys(HRP) as Network[]).find((n) => n !== network && t.startsWith(`${HRP[n]}1`));
    return invalid(
      other
        ? `This is a ${other} address, and this wallet is on ${network}. Ask for a ${network} address: it starts with ${prefix}.`
        : `A ${network} address starts with ${prefix}. Check that you copied the whole address.`,
    );
  }
  try {
    const bytes = decodeAddress(t, network);
    return { state: "ok", address: t, kind: addressKind(bytes), bytes };
  } catch (e) {
    const why = e instanceof Error ? e.message : "";
    if (why.includes("payload")) return invalid("This is not a Swanomaly address. Ask the recipient to copy it again from their wallet.");
    return invalid(
      t.length < addressLength(network)
        ? "This address looks cut short. Copy the whole address and paste it again."
        : "This address has a typing error: its checksum does not match. Compare it with the original, group by group.",
    );
  }
}

/** An address as a prefix and groups of `size` characters, for reading it aloud or checking it against another copy. */
export function chunkAddress(address: string, size = 4): { prefix: string; groups: string[] } {
  const at = address.indexOf("1") + 1;
  const prefix = address.slice(0, at);
  const rest = address.slice(at);
  const groups: string[] = [];
  for (let i = 0; i < rest.length; i += size) groups.push(rest.slice(i, i + size));
  return { prefix, groups };
}

/* ---------- Amount ---------- */

export type AmountCheck =
  | { state: "empty" }
  | { state: "invalid" }
  /** The balance is not known yet: the amount cannot be checked, and nothing is assumed. */
  | { state: "unknown" }
  | { state: "too_much"; max: bigint | null }
  | { state: "ok"; amount: bigint };

/**
 * Checks an amount against the spendable balance and the fee. `amount` is the parsed value (`null` when the text is not
 * a valid amount); `typed` says whether anything was typed. A balance that is not known is never treated as zero.
 */
export function checkAmount(amount: bigint | null, typed: boolean, spendable: bigint | null, fee: bigint | null): AmountCheck {
  if (!typed) return { state: "empty" };
  if (amount === null) return { state: "invalid" };
  if (spendable === null || fee === null) return { state: "unknown" };
  if (amount + fee > spendable) return { state: "too_much", max: spendable > fee ? spendable - fee : null };
  return { state: "ok", amount };
}

/* ---------- Activity ---------- */

/** A transaction as the public API serves it (the fields the wallets use). */
export interface TxLike {
  id: string;
  height: number;
  sender: string;
  nonce: number;
  fee: number;
  kind: string;
  recipient: string | null;
  amount: number | null;
  memo?: string | null;
}

export type Direction = "sent" | "received" | "moved" | "other";

export interface TxSummary {
  direction: Direction;
  /** The other party: the recipient of a payment sent, the sender of a payment received. */
  counterparty: string | null;
  /** Signed from the wallet's point of view: negative when it leaves, zero for a move between the wallet's own addresses. */
  delta: number | null;
  title: string;
}

const sentenceCase = (s: string) => {
  const t = s.replace(/[_-]+/g, " ").trim().toLowerCase();
  return t === "" ? "Transaction" : `${t[0]!.toUpperCase()}${t.slice(1)}`;
};

/** Names a transaction from the wallet's point of view; `own` holds the wallet's addresses (hybrid and classical). */
export function describeTx(tx: TxLike, own: ReadonlySet<string>): TxSummary {
  const out = own.has(tx.sender);
  if (tx.kind !== "transfer") {
    return { direction: "other", counterparty: tx.recipient, delta: null, title: sentenceCase(tx.kind) };
  }
  const internal = out && tx.recipient !== null && own.has(tx.recipient);
  if (internal) return { direction: "moved", counterparty: tx.recipient, delta: 0, title: "Moved between your addresses" };
  if (out) return { direction: "sent", counterparty: tx.recipient, delta: tx.amount === null ? null : -tx.amount, title: "Sent" };
  return { direction: "received", counterparty: tx.sender, delta: tx.amount, title: "Received" };
}

/** One list from several, newest first; a payment between the wallet's own addresses appears once. */
export function mergeActivity<T extends TxLike>(...lists: readonly (readonly T[])[]): T[] {
  return [...new Map(lists.flat().map((t) => [t.id, t])).values()].sort((a, b) => b.height - a.height || b.nonce - a.nonce);
}

/** Blocks on top of a transaction's block, itself included; `null` when the chain tip is not known. */
export function confirmationsOf(tip: number | null, height: number): number | null {
  return tip === null ? null : Math.max(1, tip - height + 1);
}

/** A payment this device broadcast and the network accepted. It stays in the list as pending until a block includes it. */
export interface OutboxEntry {
  id: string;
  from: string;
  to: string;
  amount: number;
  fee: number;
  /** Milliseconds since the epoch. */
  at: number;
  /** The signed transaction (hex, public once broadcast), kept to send it again while it waits for a block. */
  raw?: string;
}

/** Outbox entries the chain does not list yet. */
export function stillPending(outbox: readonly OutboxEntry[], chain: readonly { id: string }[]): OutboxEntry[] {
  const seen = new Set(chain.map((t) => t.id));
  return outbox.filter((e) => !seen.has(e.id));
}

/**
 * A payment that has waited this long is shown as slower than usual. A block is aimed at every two minutes and the time
 * between two blocks varies a lot, so ten minutes is past what chance alone explains in all but a few cases in a hundred.
 */
export const SLOW_AFTER_MS = 600_000;

/**
 * A payment still waiting is handed to the network again this often: a node keeps waiting transactions in memory only, so a
 * restart forgets them. The same signed bytes give the same transaction: sending them twice can never pay twice.
 */
export const REBROADCAST_AFTER_MS = 90_000;

/** The pending payments whose signed bytes are due to be sent again. `lastSent` holds the last attempt of each id. */
export function dueForRebroadcast(pending: readonly OutboxEntry[], lastSent: ReadonlyMap<string, number>, now: number): OutboxEntry[] {
  return pending.filter((e) => e.raw !== undefined && now - (lastSent.get(e.id) ?? e.at) >= REBROADCAST_AFTER_MS);
}

/** Optional device lock of a native wallet: whether opening it asks for the device's biometrics or passcode. */
export function deviceLockRequired(setting: string | null): boolean {
  return setting !== "off";
}

/** Why part of a balance cannot be spent yet (consensus: reward maturity, testnet payout vesting). */
export const LOCKED_NOTE =
  "A mining reward becomes spendable 720 blocks after its block, about a day. A testnet program payout is released little by little over about six months.";

/* ---------- The server ---------- */

/**
 * A node refuses an address of another network, so a wallet pointed at the wrong server (a testnet app on the servers the mainnet took over,
 * or the reverse) can read nothing there and send nothing. Returns the words for that case, `null` for any other failure.
 */
export function otherNetworkMessage(error: string): string | null {
  return /address prefix does not match the network/i.test(error)
    ? "This server is on another network than this wallet. Your recovery phrase and funds are not affected: use a server of this wallet's network, or update the app."
    : null;
}
