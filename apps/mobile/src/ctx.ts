// What every screen of an unlocked wallet is given.
import type { AccountKind, KeyPair, Network, WalletAccounts } from "@swanomaly/wallet";

import type { RigHub, RigView } from "./rigs.ts";

export interface Ctx {
  network: Network;
  apiBase: string;
  /** The primary address: the hybrid (quantum-resistant, version 0x01) address of the recovery phrase. */
  address: string;
  /** Both accounts of the phrase: hybrid (primary) and classical (advanced, the address of earlier wallets). */
  accounts: WalletAccounts;
  /** The account the screens are showing: the hybrid one unless the person picked the classical one. */
  account: AccountKind;
  setAccount: (k: AccountKind) => void;
  key: KeyPair;
  rigs: RigView[];
  hub: RigHub;
}
