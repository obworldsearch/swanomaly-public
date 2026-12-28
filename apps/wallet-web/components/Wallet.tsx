"use client";
// The web wallet (§17.2): onboarding, unlock and the unlocked screens. Keys exist only in this component's memory while
// unlocked; locking (by hand or after the auto-lock delay) drops them.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";

import { Banner, Button, Checkbox, Dialog, Icon, Input } from "@swanomaly/ui/components";
import { type KeyPair, type Network, type VaultRecord, type WalletAccounts, accountKey, walletAccounts, wipeKeys } from "@swanomaly/wallet";
import { ago } from "@swanomaly/ui";

import { openVault } from "../lib/api.ts";
import { ActiveProvider } from "../lib/active.tsx";
import { ChainProvider, friendly, useChain } from "../lib/chain.tsx";
import { networkLabel, networkNote } from "../lib/network.ts";
import { outbox } from "../lib/outbox.ts";
import { markVault } from "../lib/vaultFlag.ts";
import { type View, hrefOf, useRoute } from "../lib/route.ts";
import { type Saved, type Settings, DEFAULT_SETTINGS, forgetVault, loadSettings, loadVault, saveSettings, saveVault } from "../lib/store.ts";
import { AccountSwitcher } from "./Accounts.tsx";
import { Activity, ActivityDetail } from "./Activity.tsx";
import { AddressBlock, Card } from "./bits.tsx";
import { HybridPage } from "./Hybrid.tsx";
import { Home } from "./Home.tsx";
import { Onboarding } from "./Onboarding.tsx";
import { Receive } from "./Receive.tsx";
import { Send } from "./Send.tsx";
import { SettingsView } from "./Settings.tsx";

export interface Session {
  network: Network;
  /** The primary address: the hybrid (quantum-resistant, version 0x01) address of the recovery phrase. */
  address: string;
  /** Both accounts of the phrase: hybrid (primary) and classical (advanced, the address of earlier wallets). */
  accounts: WalletAccounts;
  key: KeyPair;
  record: VaultRecord;
  explorer: string | null;
}

type State = { kind: "loading" } | { kind: "new" } | { kind: "locked"; saved: Saved } | { kind: "open"; session: Session };

const NAV: { view: View; label: string; icon: "wallet" | "send" | "receive" | "activity" | "settings" }[] = [
  { view: "home", label: "Home", icon: "wallet" },
  { view: "send", label: "Send", icon: "send" },
  { view: "receive", label: "Receive", icon: "receive" },
  { view: "activity", label: "Activity", icon: "activity" },
  { view: "settings", label: "Settings", icon: "settings" },
];

export function Wallet({ network, explorer, hasVault }: { network: Network; explorer: string | null; hasVault: boolean }) {
  // Without the vault flag the first screen is known: the set-up card, rendered on the server. The client still reads the vault.
  const [state, setState] = useState<State>(hasVault ? { kind: "loading" } : { kind: "new" });
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [storageError, setStorageError] = useState<string | null>(null);
  const [intro, setIntro] = useState(true);

  useEffect(() => {
    Promise.all([loadVault(), loadSettings()])
      .then(([saved, s]) => {
        setSettings(s);
        markVault(saved !== null && saved !== undefined && saved.network === network);
        setState(saved && saved.network === network ? { kind: "locked", saved } : { kind: "new" });
      })
      .catch(() => setStorageError("This browser blocks local storage (private mode?). The wallet needs it to keep the encrypted vault."));
  }, [network]);

  /** Opens the session and returns its primary (hybrid) address. */
  const open = useCallback(
    (phrase: string, record: VaultRecord): string => {
      const key = accountKey(phrase, network, 0);
      const accounts = walletAccounts(key, network);
      setState({ kind: "open", session: { network, address: accounts.hybrid.address, accounts, key, record, explorer } });
      window.location.hash = hrefOf("home");
      return accounts.hybrid.address;
    },
    [network, explorer],
  );

  const lock = useCallback(() => {
    setState((s) => {
      if (s.kind !== "open") return s;
      wipeKeys(s.session.key);
      outbox.reset();
      return { kind: "locked", saved: { record: s.session.record, network: s.session.network, address: s.session.address } };
    });
  }, []);

  useAutoLock(state.kind === "open", settings.autoLockMinutes, lock);

  const showIntro = state.kind === "loading" || state.kind === "locked" || (state.kind === "new" && intro);
  let body;
  if (storageError)
    body = (
      <Card className="w-narrow w-state" tone="danger">
        <span className="w-state__icon" aria-hidden="true">
          <Icon name="alert" size={24} />
        </span>
        <h2 className="w-card__title">This browser blocks storage</h2>
        <p className="w-muted" role="alert">
          {storageError} Open the wallet in a normal window, or allow site data for this address. Your funds are not affected: they are on the network, and your recovery phrase restores the wallet anywhere.
        </p>
      </Card>
    );
  else if (state.kind === "loading")
    body = (
      <div className="w-card w-narrow w-loading" role="status" aria-label="Loading the wallet">
        <span aria-hidden="true" className="w-loading__ring" />
        <p className="w-muted">Opening your wallet…</p>
      </div>
    );
  else if (state.kind === "new")
    body = (
      <Onboarding
        network={network}
        onIntro={setIntro}
        onDone={(phrase, record) => {
          // The saved address is a label for the locked screen; the session derives its own keys.
          const key = accountKey(phrase, network, 0);
          const address = walletAccounts(key, network).hybrid.address;
          wipeKeys(key);
          void saveVault({ record, network, address }).then(() => {
            markVault(true);
            open(phrase, record);
          });
        }}
      />
    );
  else if (state.kind === "locked")
    body = (
      <Unlock
        saved={state.saved}
        onOpen={(phrase) => {
          const address = open(phrase, state.saved.record);
          // A wallet saved before the hybrid default shows its old address on the locked screen: update the label.
          if (address !== state.saved.address) void saveVault({ record: state.saved.record, network, address });
        }}
        onForget={async () => {
          await forgetVault();
          markVault(false);
          setIntro(true);
          setState({ kind: "new" });
        }}
      />
    );
  else
    body = (
      <ChainProvider session={state.session}>
        <ActiveProvider>
          <Shell
            session={state.session}
            settings={settings}
            onSettings={(s) => {
              setSettings(s);
              void saveSettings(s);
            }}
            onLock={lock}
            onForget={async () => {
              wipeKeys(state.session.key);
              outbox.reset();
              await forgetVault();
              markVault(false);
              window.location.hash = "";
              setIntro(true);
              setState({ kind: "new" });
            }}
          />
        </ActiveProvider>
      </ChainProvider>
    );

  return (
    <div id="w-root" data-state={state.kind} data-intro={showIntro ? "on" : "off"}>
      {body}
    </div>
  );
}

/** Locks after `minutes` without a pointer, key or focus event, and when the tab stays hidden as long. */
function useAutoLock(active: boolean, minutes: number, lock: () => void) {
  const last = useRef(Date.now());
  useEffect(() => {
    if (!active) return;
    last.current = Date.now();
    const touch = () => {
      last.current = Date.now();
    };
    const events = ["pointerdown", "keydown", "focus"] as const;
    for (const e of events) window.addEventListener(e, touch);
    const timer = window.setInterval(() => {
      if (Date.now() - last.current >= minutes * 60_000) lock();
    }, 5_000);
    return () => {
      for (const e of events) window.removeEventListener(e, touch);
      window.clearInterval(timer);
    };
  }, [active, minutes, lock]);
}

/* ---------- Unlocked shell ---------- */

function Shell({ session, settings, onSettings, onLock, onForget }: { session: Session; settings: Settings; onSettings: (s: Settings) => void; onLock: () => void; onForget: () => Promise<void> }) {
  const { route, go } = useRoute();
  const chain = useChain();
  const navSlot = useSlot("w-nav");
  const slot = useSlot("w-actions");
  const acctSlot = useSlot("w-account");
  const narrow = useNarrow();
  const note = session.network === "mainnet" ? null : networkNote(session.network);
  return (
    <div className="w-app" data-network={session.network}>
      {!narrow && acctSlot ? createPortal(<AccountSwitcher session={session} />, acctSlot) : null}
      {slot
        ? createPortal(
            <Button variant="ghost" iconStart="lock" onClick={onLock} data-testid="lock" aria-label="Lock the wallet" className="w-lock">
              Lock
            </Button>,
            slot,
          )
        : null}
      {navSlot
        ? createPortal(
            <nav className="w-nav" aria-label="Wallet">
              <ul>
                {NAV.map((n) => {
                  const current = route.view === n.view;
                  return (
                    <li key={n.view}>
                      <a href={hrefOf(n.view)} className="w-nav__link" aria-current={current ? "page" : undefined} data-testid={`nav-${n.view}`}>
                        <Icon name={n.icon} size={20} />
                        <span>{n.label}</span>
                      </a>
                    </li>
                  );
                })}
              </ul>
            </nav>,
            navSlot,
          )
        : null}
      <div className="w-main" data-view={route.view}>
        {narrow ? (
          <div className="w-switch-row">
            <AccountSwitcher session={session} />
          </div>
        ) : null}
        {note ? (
          <p className="w-netnote" data-testid="network-note">
            <Icon name="info" size={16} />
            <span>
              <strong>{networkLabel(session.network)}.</strong> {note.body}
            </span>
          </p>
        ) : null}
        {chain.error ? (
          <Banner
            tone="warning"
            title="You are offline"
            action={
              <Button size="sm" variant="secondary" onClick={chain.refresh}>
                Try again
              </Button>
            }
          >
            {friendly(chain.error)} {chain.updatedAt ? `Balances may be out of date: last read ${ago(chain.updatedAt / 1000)}.` : "Your balance has not been read yet."} Payments are paused until the connection is back.
          </Banner>
        ) : null}
        {route.view === "home" ? <Home session={session} go={go} /> : null}
        {route.view === "send" ? <Send session={session} go={go} /> : null}
        {route.view === "receive" ? <Receive session={session} /> : null}
        {route.view === "activity" && !route.id ? <Activity session={session} /> : null}
        {route.view === "activity" && route.id ? <ActivityDetail session={session} id={route.id} /> : null}
        {route.view === "hybrid" ? <HybridPage session={session} /> : null}
        {route.view === "settings" ? <SettingsView session={session} settings={settings} onSettings={onSettings} onLock={onLock} onForget={onForget} /> : null}
      </div>
    </div>
  );
}

/** Phones: the account switcher sits at the top of the content instead of the crowded header. */
function useNarrow(): boolean {
  return useSyncExternalStore(
    (l) => {
      const m = window.matchMedia("(max-width: 599.98px)");
      m.addEventListener("change", l);
      return () => m.removeEventListener("change", l);
    },
    () => window.matchMedia("(max-width: 599.98px)").matches,
    () => false,
  );
}

/** A slot in the server-rendered header, found after mount, so the Lock button sits in the app bar. */
function useSlot(id: string): HTMLElement | null {
  const [el, setEl] = useState<HTMLElement | null>(null);
  useEffect(() => setEl(document.getElementById(id)), [id]);
  return el;
}

/* ---------- Unlock ---------- */

function Unlock({ saved, onOpen, onForget }: { saved: Saved; onOpen: (phrase: string) => void; onForget: () => Promise<void> }) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [forgetting, setForgetting] = useState(false);
  const [sure, setSure] = useState(false);
  const passkey = saved.record.source.kind === "passkey";

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      onOpen(await openVault(saved.record, passkey ? null : password));
    } catch (e) {
      const why = e instanceof Error ? e.message : "";
      setError(passkey ? (/PRF/.test(why) ? why : "The passkey was not accepted. Try again, or remove the wallet and restore it from your recovery phrase.") : "That password did not open the wallet. Check it and try again; the wallet cannot recover a password for you.");
      setBusy(false);
    }
  };

  return (
    <Card className="w-narrow w-unlock">
      <span className="w-unlock__lock" aria-hidden="true">
        <Icon name="lock" size={24} />
      </span>
      <div className="w-unlock__head">
        <h2 className="w-card__title">Welcome back</h2>
        <p className="w-muted">This wallet is on this device, locked. Unlock it to see your balance and send.</p>
      </div>
      <div className="w-unlock__addr">
        <span className="w-eyebrow">{networkLabel(saved.network)} · hybrid address</span>
        <AddressBlock address={saved.address} />
      </div>
      <form
        className="w-form"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        {passkey ? null : (
          <Input label="Password" type="password" autoComplete="current-password" autoFocus value={password} onChange={(e) => setPassword(e.target.value)} error={error ?? undefined} />
        )}
        {passkey && error ? <Banner tone="danger" title="Could not unlock">{error}</Banner> : null}
        <Button type="submit" variant="primary" size="lg" fullWidth loading={busy} disabled={!passkey && password.length === 0} iconStart={passkey ? "lock" : undefined}>
          {passkey ? "Unlock with your passkey" : "Unlock"}
        </Button>
      </form>
      <div className="w-rule" />
      <button type="button" className="w-link" onClick={() => setForgetting(true)}>
        Use another wallet
      </button>
      <Dialog
        open={forgetting}
        onClose={() => {
          setForgetting(false);
          setSure(false);
        }}
        title="Remove this wallet from this browser?"
        description="This deletes the encrypted wallet stored here. Without the 24-word recovery phrase, the funds are lost for good."
        footer={
          <>
            <Button variant="secondary" onClick={() => setForgetting(false)}>
              Keep it
            </Button>
            <Button variant="critical" disabled={!sure} onClick={() => void onForget()}>
              Remove from this browser
            </Button>
          </>
        }
      >
        <Checkbox label="I have my recovery phrase written down." checked={sure} onChange={(e) => setSure(e.target.checked)} />
      </Dialog>
    </Card>
  );
}
