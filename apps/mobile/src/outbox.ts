// Payments this device broadcast and the network accepted, and the next nonce of each account. A payment stays in the list
// as pending until a block lists it, so the person sees it at once and a second payment does not reuse its nonce. Memory
// only: public data, gone with the app process. No React here, so node can test it.
import type { OutboxEntry } from "@swanomaly/wallet";

/** The next nonce: the account's, or one past a transaction this app sent that is not mined yet. */
export const pendingNonce = new Map<string, number>();

let entries: readonly OutboxEntry[] = [];
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export const outbox = {
  all: (): readonly OutboxEntry[] => entries,
  add(e: OutboxEntry) {
    entries = [e, ...entries.filter((x) => x.id !== e.id)];
    emit();
  },
  reset() {
    entries = [];
    pendingNonce.clear();
    emit();
  },
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => void listeners.delete(l);
  },
};
