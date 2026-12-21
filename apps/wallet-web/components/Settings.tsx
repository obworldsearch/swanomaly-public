"use client";
// Settings: security (lock, recovery phrase after authentication), appearance, network, Advanced (the classical account with
// its move and in-place conversion flows), and removing the wallet from this browser.
import { useEffect, useMemo, useState } from "react";

import { ago, swnm } from "@swanomaly/ui";
import {
  Amount,
  Banner,
  Button,
  Checkbox,
  Dialog,
  Icon,
  Input,
  LiveIndicator,
  Segmented,
  Select,
  Skeleton,
  formatAmount,
} from "@swanomaly/ui/components";
import {
  CHAIN_ID,
  conversionFees,
  conversionPhase,
  hybridKeyPairFor,
  kilobytes,
  minimumFee,
  paymentCost,
  runConversion,
  signTransfer,
  spenderFor,
  sweepAmount,
  toHex,
  transactionId,
} from "@swanomaly/wallet";

import { account, broadcast, history, openVault } from "../lib/api.ts";
import { friendly, useChain } from "../lib/chain.tsx";
import { addressPrefix, networkLabel } from "../lib/network.ts";
import { hrefOf } from "../lib/route.ts";
import { outbox, pendingNonce } from "../lib/outbox.ts";
import type { Settings } from "../lib/store.ts";
import { useTheme } from "../lib/theme.ts";
import { AddressBlock, Card, Fact, PageTitle, Words } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

export function SettingsView({ session, settings, onSettings, onLock, onForget }: { session: Session; settings: Settings; onSettings: (s: Settings) => void; onLock: () => void; onForget: () => Promise<void> }) {
  const chain = useChain();
  const [theme, setTheme] = useTheme();
  const passkey = session.record.source.kind === "passkey";
  return (
    <>
      <PageTitle lead="Security, your addresses, appearance and the network.">Settings</PageTitle>
      <div className="w-stack-lg">
        <Card title="Security">
          <div className="w-setting">
            <div>
              <p className="w-setting__label">Lock the wallet</p>
              <p className="w-muted">Clears the keys from this tab's memory. You unlock with {passkey ? "your passkey" : "your password"}.</p>
            </div>
            <Button variant="secondary" iconStart="lock" onClick={onLock}>
              Lock now
            </Button>
          </div>
          <Select
            label="Lock automatically after"
            value={String(settings.autoLockMinutes)}
            onChange={(e) => onSettings({ ...settings, autoLockMinutes: Number(e.target.value) })}
            options={[5, 15, 30, 60].map((m) => ({ value: String(m), label: `${m} minutes without use${m === 15 ? " (default)" : ""}` }))}
            hint="The wallet also locks when you close the tab."
          />
          <RecoveryPhrase session={session} />
        </Card>

        <Card title="Your addresses">
          <p className="w-muted">
            One recovery phrase gives two accounts: the hybrid account, your primary address starting with <code className="w-code-inline">{addressPrefix(session.network)}</code>, and the classical account of earlier wallets.
          </p>
          <AddressBlock address={session.accounts.hybrid.address} />
          <div>
            <a className="swn-btn" data-variant="secondary" data-size="md" href={hrefOf("hybrid")}>
              <span className="swn-btn__label">How the two addresses work</span>
            </a>
          </div>
        </Card>

        <Card title="Appearance">
          <Segmented
            label="Theme"
            value={theme}
            onChange={(v) => setTheme(v === "paper" ? "paper" : "ink")}
            options={[
              { value: "ink", label: "Dark", icon: "moon" },
              { value: "paper", label: "Light", icon: "sun" },
            ]}
          />
        </Card>

        <Card title="Network">
          <dl className="w-facts">
            <Fact label="Network">{networkLabel(session.network)}</Fact>
            <Fact label="Connection">
              <LiveIndicator state={chain.error ? "offline" : chain.hybrid ? "live" : "connecting"} />
            </Fact>
            <Fact label="Last read">{chain.updatedAt ? ago(chain.updatedAt / 1000) : <span className="w-muted">Not yet</span>}</Fact>
            <Fact label="Chain height">{chain.tip === null ? <span className="w-muted">Not known yet</span> : <span className="w-num">{chain.tip.toLocaleString("en-US")}</span>}</Fact>
            {session.explorer ? (
              <Fact label="Explorer">
                <a className="w-link" href={session.explorer} target="_blank" rel="noreferrer">
                  Open the explorer
                </a>
              </Fact>
            ) : null}
          </dl>
          {chain.error ? <p className="w-muted">{friendly(chain.error)} The wallet keeps trying every few seconds.</p> : null}
        </Card>

        <AdvancedCard session={session} />
        <QuantumCard session={session} />

        <Card title="Remove this wallet" tone="danger">
          <p className="w-muted">Deletes the encrypted wallet from this browser. Your funds stay on the network and come back when you restore the wallet from your 24-word recovery phrase.</p>
          <RemoveWallet onForget={onForget} />
        </Card>
      </div>
    </>
  );
}

/* ---------- Recovery phrase ---------- */

function RecoveryPhrase({ session }: { session: Session }) {
  const [phrase, setPhrase] = useState<string | null>(null);
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const passkey = session.record.source.kind === "passkey";

  // The phrase hides again by itself after a minute.
  useEffect(() => {
    if (phrase === null) return;
    const t = window.setTimeout(() => setPhrase(null), 60_000);
    return () => window.clearTimeout(t);
  }, [phrase]);

  const reveal = async () => {
    setError(null);
    setBusy(true);
    try {
      setPhrase(await openVault(session.record, passkey ? null : password));
      setPassword("");
    } catch (e) {
      setError(passkey ? "The passkey was not accepted. Try again." : "That did not unlock the wallet. Check your password and try again.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="w-setting w-setting--col">
      <div>
        <p className="w-setting__label">Recovery phrase</p>
        <p className="w-muted">Your 24 words are the only backup. We ask you to unlock again before showing them.</p>
      </div>
      {phrase ? (
        <>
          <Banner tone="warning" title="Anyone who sees these words can take your funds">Make sure nobody is looking and nothing is recording your screen. The words hide again in one minute.</Banner>
          <Words phrase={phrase} />
          <div>
            <Button variant="secondary" iconStart="eye-off" onClick={() => setPhrase(null)}>
              Hide the phrase
            </Button>
          </div>
        </>
      ) : (
        <form
          className="w-form"
          onSubmit={(e) => {
            e.preventDefault();
            void reveal();
          }}
        >
          {passkey ? null : <Input label="Password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} error={error ?? undefined} />}
          {passkey && error ? <Banner tone="danger" title="Could not unlock">{error}</Banner> : null}
          <div>
            <Button type="submit" variant="secondary" iconStart="eye" loading={busy} disabled={!passkey && password.length === 0}>
              Show the recovery phrase
            </Button>
          </div>
        </form>
      )}
    </div>
  );
}

function RemoveWallet({ onForget }: { onForget: () => Promise<void> }) {
  const [open, setOpen] = useState(false);
  const [sure, setSure] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <div>
        <Button variant="secondary" iconStart="trash" onClick={() => setOpen(true)}>
          Remove from this browser
        </Button>
      </div>
      <Dialog
        open={open}
        onClose={() => {
          setOpen(false);
          setSure(false);
        }}
        title="Remove this wallet from this browser?"
        description="Without the 24-word recovery phrase, the funds are lost for good. This cannot be undone."
        footer={
          <>
            <Button variant="secondary" onClick={() => setOpen(false)}>
              Keep it
            </Button>
            <Button
              variant="critical"
              disabled={!sure}
              loading={busy}
              onClick={() => {
                setBusy(true);
                void onForget();
              }}
            >
              Remove from this browser
            </Button>
          </>
        }
      >
        <Checkbox label="I have my 24-word recovery phrase written down." checked={sure} onChange={(e) => setSure(e.target.checked)} />
      </Dialog>
    </>
  );
}

/* ---------- Advanced: the classical account ---------- */

/**
 * Advanced: the classical (v0) address of the same recovery phrase. Its balance is shown, it can be emptied into the hybrid address
 * by an ordinary payment, or converted in place to a hybrid key (the older opt-in flow, which keeps this address).
 */
function AdvancedCard({ session }: { session: Session }) {
  const chain = useChain();
  const acct = chain.classical;
  const txs = chain.classicalTxs;
  const { accounts } = session;
  const chainId = CHAIN_ID[session.network];
  const phase = acct && txs ? conversionPhase(acct.multisig, txs.filter((t) => t.sender === accounts.classical.address)) : null;
  const spender = phase ? spenderFor(accounts, "classical", phase) : null;
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const nonce = acct ? Math.max(acct.nonce, pendingNonce.get(accounts.classical.address) ?? 0) : null;
  const probe = { chainId, sender: accounts.classical.bytes, nonce: BigInt(nonce ?? 0), to: accounts.hybrid.bytes, amount: 0n, memo: new Uint8Array() };
  const fee = spender ? minimumFee(probe, spender.scheme) : null;
  const amount = acct && fee !== null ? sweepAmount(BigInt(acct.spendable), fee) : null;

  const move = async () => {
    if (!spender || fee === null || amount === null || nonce === null) return;
    setBusy(true);
    setError(null);
    try {
      const tx = { ...probe, fee, amount };
      const res = await broadcast(toHex(signTransfer(tx, spender.signer)));
      if (res.id !== toHex(transactionId(tx))) throw new Error("the node returned another transaction id");
      pendingNonce.set(accounts.classical.address, nonce + 1);
      outbox.add({ id: res.id, from: accounts.classical.address, to: accounts.hybrid.address, amount: Number(amount), fee: Number(fee), at: Date.now() });
      setDone(res.id);
      setAsking(false);
      chain.refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "the transaction was refused");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Advanced: classical address">
      <p className="w-muted">
        Your recovery phrase also gives the classical address that wallets made before the hybrid default used. It is derived from the same phrase, so nothing else needs saving, and its funds are yours. Its Ed25519 key is not quantum-resistant.
      </p>
      <AddressBlock address={accounts.classical.address} testId="classical-address-settings" />
      <dl className="w-facts">
        <Fact label="Balance">
          <span data-testid="classical-balance-settings">{acct ? <Amount value={acct.balance} /> : <Skeleton width="6rem" />}</span>
        </Fact>
      </dl>
      {acct && acct.balance > 0 && phase !== "created" ? (
        asking ? (
          <>
            <ul className="w-list">
              <li>
                One payment of {amount === null ? "nothing" : formatAmount(amount)} to your hybrid address {fee === null ? "" : `(network fee ${swnm(fee)}, taken from the classical balance)`}.
              </li>
              <li>A payment cannot be reversed once a block includes it.</li>
            </ul>
            {amount === null ? <Banner tone="danger" title="The balance does not cover the fee">Wait until more funds arrive, or keep using this address.</Banner> : null}
            <div className="w-actions">
              <Button variant="secondary" onClick={() => setAsking(false)} disabled={busy}>
                Cancel
              </Button>
              <Button variant="primary" onClick={() => void move()} loading={busy} disabled={amount === null || chain.error !== null}>
                Move everything to the hybrid address
              </Button>
            </div>
          </>
        ) : (
          <div>
            <Button variant="secondary" onClick={() => setAsking(true)}>
              Move the funds to my hybrid address
            </Button>
          </div>
        )
      ) : null}
      {done ? (
        <Banner tone="success" title="Sent" data-testid="moved">
          The funds reach your hybrid address once a block includes the payment. Follow it in Activity.
        </Banner>
      ) : null}
      {error ? <Banner tone="danger" title="The payment was not sent">Nothing moved and your balance did not change. Try again in a moment. Detail: {error}</Banner> : null}
    </Card>
  );
}

/** Moves the account to a hybrid Ed25519 + ML-DSA-65 key in two transactions, without changing its address. */
function QuantumCard({ session }: { session: Session }) {
  const chain = useChain();
  const classicalAddress = session.accounts.classical.address;
  const acct = chain.classical;
  const txs = chain.classicalTxs;
  const hybrid = useMemo(() => hybridKeyPairFor(session.key), [session.key]);
  const own = session.key;
  const phase = acct && txs ? conversionPhase(acct.multisig, txs.filter((t) => t.sender === classicalAddress)) : null;
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const chainId = CHAIN_ID[session.network];
  const fees = conversionFees(chainId, own, hybrid);
  const total = fees.create + fees.update;
  const payment = paymentCost("hybrid", chainId);

  const convert = async () => {
    setBusy(true);
    setError(null);
    try {
      await runConversion({
        chainId,
        own,
        hybrid,
        io: {
          account: () => account(classicalAddress),
          history: async () => (await history(classicalAddress)).filter((t) => t.sender === classicalAddress),
          broadcast,
          wait: (ms) => new Promise((r) => window.setTimeout(r, ms)),
          now: () => Date.now(),
        },
        pendingNonce: () => pendingNonce.get(classicalAddress) ?? 0,
        setPendingNonce: (n) => pendingNonce.set(classicalAddress, n),
        onStatus: setStatus,
      });
      setAsking(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : "the conversion failed");
    } finally {
      setBusy(false);
    }
  };

  if (phase === null) return null;
  if (phase === "hybrid") {
    return (
      <Card title="Advanced: classical address, quantum protection">
        <p className="w-muted">This classical address was converted in place to a hybrid key: an Ed25519 key and an ML-DSA-65 key (FIPS 204). A payment needs both signatures, so a future quantum computer that forges the Ed25519 half still cannot spend.</p>
        <p className="w-muted">The address did not change. Payments are larger (about {kilobytes(payment.bytes)}), so their network fee is about {swnm(payment.fee)}.</p>
        {status ? <p role="status">{status}</p> : null}
      </Card>
    );
  }
  return (
    <Card title="Advanced: classical address, quantum protection">
      <p className="w-muted">
        {phase === "created"
          ? "The conversion is half done: the first transaction is in the chain, the second is not. Finish it to be able to send again."
          : "Today the classical address is protected by an Ed25519 key. A large quantum computer could one day forge it. Instead of moving the funds, you can add an ML-DSA-65 key (FIPS 204) to this same address so that a payment needs both signatures."}
      </p>
      {asking || phase === "created" ? (
        <>
          <ul className="w-list">
            <li>
              Two transactions, about {swnm(total)} of network fees in total (about {kilobytes(Number(fees.create / 10n))} each).
            </li>
            <li>Your address and your funds do not move.</li>
            <li>
              Each payment afterwards is about {kilobytes(payment.bytes)} and costs about {swnm(payment.fee)} of network fee.
            </li>
            <li>Keep this tab open until it says Done. If you close it, come back here and finish.</li>
            <li>The recovery phrase gives both keys; nothing else to save.</li>
          </ul>
          <div className="w-actions">
            {phase === "created" || busy ? null : (
              <Button variant="secondary" onClick={() => setAsking(false)}>
                Cancel
              </Button>
            )}
            <Button variant="primary" onClick={() => void convert()} loading={busy}>
              {phase === "created" ? "Finish the conversion" : "Convert the classical address"}
            </Button>
          </div>
        </>
      ) : (
        <div>
          <Button variant="secondary" onClick={() => setAsking(true)}>
            Convert the classical address in place
          </Button>
        </div>
      )}
      {status ? <p role="status">{status}</p> : null}
      {error ? <Banner tone="danger" title="The conversion stopped">{error}</Banner> : null}
    </Card>
  );
}
