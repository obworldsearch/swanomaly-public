"use client";
// The two accounts of one recovery phrase, shown the same way everywhere: the hybrid account (primary, quantum-resistant, the
// address to share) and the classical account (advanced, kept so earlier funds are never hidden). The switcher in the header
// chooses which one the screens look at.
import { useEffect, useId, useRef, useState } from "react";

import { Badge, Icon } from "@swanomaly/ui/components";
import { splitBalance as split } from "@swanomaly/ui/wallet";
import type { AccountKind } from "@swanomaly/wallet";

import { useActive } from "../lib/active.tsx";
import { useChain } from "../lib/chain.tsx";
import { hrefOf } from "../lib/route.ts";
import { CopyIcon, KIND_ICON, KIND_SHORT, shortAddress } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

const NAME: Record<AccountKind, string> = { hybrid: "Hybrid account", classical: "Classical account" };
const NOTE: Record<AccountKind, string> = {
  hybrid: "Every payment is signed with two keys, one of them quantum-resistant. The address to share.",
  classical: "Signed with one Ed25519 key, the address of earlier wallets. Not quantum-resistant.",
};

/** The balance of one account: the amount, a dash while it is being read (never 0), or a short reason. */
function useBalance(kind: AccountKind): number | null {
  const chain = useChain();
  return (kind === "hybrid" ? chain.hybrid : chain.classical)?.balance ?? null;
}

/** One account as a row: kind, address, balance. Used by the switcher and by the Home screen. */
export function AccountRow({ session, kind, selected, onSelect, compact = false }: { session: Session; kind: AccountKind; selected: boolean; onSelect?: () => void; compact?: boolean }) {
  const address = session.accounts[kind].address;
  const balance = useBalance(kind);
  const body = (
    <>
      <span className="w-account__icon" aria-hidden="true">
        <Icon name={KIND_ICON[kind]} size={20} />
      </span>
      <span className="w-account__main">
        <span className="w-account__name">
          {NAME[kind]}
          {kind === "hybrid" ? <Badge tone="success">Primary</Badge> : <Badge tone="neutral">Advanced</Badge>}
        </span>
        <span className="w-account__addr">{shortAddress(address)}</span>
        {compact ? null : <span className="w-account__note">{NOTE[kind]}</span>}
      </span>
      <span className="w-account__bal">
        {balance === null ? (
          <>
            <span aria-hidden="true">{"\u2014"}</span>
            <span className="swn-sr">Balance not known yet</span>
          </>
        ) : (
          <>
            {split(balance).whole}
            <span data-frac="">.{split(balance).fraction}</span>
            <small>SWNM</small>
          </>
        )}
      </span>
    </>
  );
  return onSelect ? (
    <button type="button" className="w-account" data-kind={kind} aria-pressed={selected} onClick={onSelect}>
      {body}
    </button>
  ) : (
    <div className="w-account" data-kind={kind} data-selected={selected || undefined}>
      {body}
    </div>
  );
}

/** The header chip and its panel: pick the account the screens look at, copy either address, read how they differ. */
export function AccountSwitcher({ session }: { session: Session }) {
  const { kind, set } = useActive();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const name = useId();

  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        trigger.current?.focus();
      }
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", esc);
    root.current?.querySelector<HTMLInputElement>("input:checked")?.focus();
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);

  return (
    <div className="w-switch" ref={root}>
      <button ref={trigger} type="button" className="w-switch__btn" aria-expanded={open} aria-controls={panelId} data-testid="account-switch" onClick={() => setOpen((o) => !o)}>
        <Icon name={KIND_ICON[kind]} size={16} />
        <span className="w-switch__kind">{KIND_SHORT[kind]}</span>
        <span className="w-switch__addr">{shortAddress(session.accounts[kind].address)}</span>
        <Icon name={open ? "chevron-up" : "chevron-down"} size={16} />
        <span className="swn-sr">Switch account</span>
      </button>
      {open ? (
        <div className="w-switch__panel" id={panelId} role="group" aria-label="Your accounts">
          <p className="w-switch__title">One recovery phrase, two accounts</p>
          <fieldset className="w-switch__set">
            <legend className="swn-sr">Account to use</legend>
            {(["hybrid", "classical"] as const).map((k) => (
              <div key={k} className="w-switch__row">
                <label className="w-switch__opt" data-selected={kind === k || undefined}>
                  <input
                    type="radio"
                    name={name}
                    value={k}
                    checked={kind === k}
                    onChange={() => {
                      set(k);
                      setOpen(false);
                      trigger.current?.focus();
                    }}
                  />
                  <AccountRow session={session} kind={k} selected={kind === k} compact />
                </label>
                <CopyIcon text={session.accounts[k].address} label={`Copy the ${k} address`} />
              </div>
            ))}
          </fieldset>
          <a className="w-switch__more" href={hrefOf("hybrid")} onClick={() => setOpen(false)}>
            How the two addresses work <Icon name="arrow-right" size={16} />
          </a>
        </div>
      ) : null}
    </div>
  );
}
