// Hermes has no Web Crypto: the audited @noble and @scure libraries need crypto.getRandomValues,
// which expo-crypto provides from the platform CSPRNG. Browsers already have it.
import * as ExpoCrypto from "expo-crypto";

const g = globalThis as { crypto?: { getRandomValues?: <T extends ArrayBufferView | null>(a: T) => T } };
if (!g.crypto?.getRandomValues) {
  g.crypto = { ...(g.crypto ?? {}), getRandomValues: ExpoCrypto.getRandomValues as <T extends ArrayBufferView | null>(a: T) => T };
}
