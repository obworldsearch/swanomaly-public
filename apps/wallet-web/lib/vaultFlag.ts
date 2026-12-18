// A flag cookie that says "this browser holds a vault" so the server can render the right first screen: a first-time visitor
// gets the set-up card in the HTML (fast first paint), a returning one the loading state. It holds no secret and no address;
// the vault itself stays in IndexedDB, which the client reads either way.
export const VAULT_FLAG = "w-vault";

export function markVault(present: boolean): void {
  if (typeof document === "undefined") return;
  document.cookie = present ? `${VAULT_FLAG}=1; path=/; max-age=31536000; SameSite=Strict` : `${VAULT_FLAG}=; path=/; max-age=0; SameSite=Strict`;
}
