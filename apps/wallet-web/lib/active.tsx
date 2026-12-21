"use client";
// Which of the wallet's two accounts the screens are looking at: the hybrid account (primary) or the classical one (advanced).
// It decides the balance on Home, the address on Receive and the account a payment leaves from. Memory only.
import { type ReactNode, createContext, useContext, useMemo, useState } from "react";

import type { AccountKind } from "@swanomaly/wallet";

interface Active {
  kind: AccountKind;
  set: (kind: AccountKind) => void;
}

const Ctx = createContext<Active | null>(null);

export function ActiveProvider({ children }: { children: ReactNode }) {
  const [kind, set] = useState<AccountKind>("hybrid");
  const value = useMemo(() => ({ kind, set }), [kind]);
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useActive(): Active {
  const c = useContext(Ctx);
  if (!c) throw new Error("useActive outside ActiveProvider");
  return c;
}
