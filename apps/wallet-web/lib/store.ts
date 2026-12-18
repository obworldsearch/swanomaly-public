// The vault record and the wallet's settings in IndexedDB. Only the encrypted record is stored; the
// recovery phrase and the keys live in memory while the wallet is unlocked.
import type { Network, VaultRecord } from "@swanomaly/wallet";

export interface Saved {
  record: VaultRecord;
  network: Network;
  /** The receiving address, kept so the locked screen can show which wallet this is. */
  address: string;
}

export interface Settings {
  autoLockMinutes: number;
}

export const DEFAULT_SETTINGS: Settings = { autoLockMinutes: 15 };

const DB = "swanomaly-wallet";
const STORE = "kv";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function run<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const req = f(db.transaction(STORE, mode).objectStore(STORE));
      req.onsuccess = () => resolve(req.result as T);
      req.onerror = () => reject(req.error);
    });
  } finally {
    db.close();
  }
}

export const loadVault = () => run<Saved | undefined>("readonly", (s) => s.get("vault"));
export const saveVault = (v: Saved) => run<unknown>("readwrite", (s) => s.put(v, "vault"));
export const forgetVault = () => run<unknown>("readwrite", (s) => s.delete("vault"));
export const loadSettings = async () => ({ ...DEFAULT_SETTINGS, ...((await run<Settings | undefined>("readonly", (s) => s.get("settings"))) ?? {}) });
export const saveSettings = (v: Settings) => run<unknown>("readwrite", (s) => s.put(v, "settings"));
