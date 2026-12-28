// The wallet (§17.3): balance first, receive, send in three steps (details, review, sent) like the web wallet and the mobile app,
// the classical address under Advanced, and the history. The whole screen is the vault: dense, dark, money moves only after a review.
import { useEffect, useMemo, useState } from "react";
import { encode as qrEncode } from "uqr";

import { swnm } from "@swanomaly/ui";
import { Amount, Badge, Button, type Column, EmptyState, Hash, Icon, Input, Select, Table } from "@swanomaly/ui/components";

import { type Account, type AccountKind, type LinkResult, type PaymentCosts, type Quantum, type Quote, type State, type Tx, commands, message } from "./commands.ts";
import { classicalHasFunds, directionOf, hybridSentence, kilobytes, mergeHistory } from "./wallet-view.ts";
import { usePoll } from "./hooks.ts";
import { IRREVERSIBLE, SEND_STEPS, type SendStep, checkDraft, reviewRows, stepNumber } from "./send-flow.ts";
import { addressProblem } from "./network-view.ts";
import { Card, ErrorNote, Facts, Loading, Note, Page, SealPress, Steps, Vault } from "./ui.tsx";

type Props = { state: State; onState: (s: State) => void };

const overview = () => commands.overview();

/** Size and fee of a payment per account kind, read once from the core (the fee rule; nothing typed here). */
function useCosts(): PaymentCosts | null {
  const [costs, setCosts] = useState<PaymentCosts | null>(null);
  useEffect(() => {
    let live = true;
    commands.cost().then((c) => live && setCosts(c)).catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  return costs;
}

function Qr({ text }: { text: string }) {
  const { data, size } = useMemo(() => qrEncode(text, { ecc: "M", border: 2 }), [text]);
  const cells: string[] = [];
  data.forEach((row, y) => row.forEach((on, x) => on && cells.push(`M${x} ${y}h1v1h-1z`)));
  return (
    <svg viewBox={`0 0 ${size} ${size}`} width="176" height="176" role="img" aria-label={`QR code of ${text}`} className="dk-qr" shapeRendering="crispEdges">
      <path d={cells.join("")} fill="var(--color-ink-950)" />
    </svg>
  );
}

export function WalletScreen({ state, onState }: Props) {
  const address = state.wallet.address ?? state.wallet.payout_only;
  const { data, error, reload } = usePoll(overview, 5_000);
  const costs = useCosts();
  const [restart, setRestart] = useState<unknown>(null);

  if (!address) {
    return (
      <Page title="Wallet" subtitle="Balance, receive and send.">
        <EmptyState
          title="There is no wallet on this computer"
          headingLevel={2}
          icon="wallet"
          actions={
            <Button
              variant="primary"
              onClick={() =>
                commands
                  .saveConfig({ ...state.config, onboarded: false })
                  .then(onState)
                  .catch((e: unknown) => setRestart(message(e)))
              }
            >
              Create or import a wallet
            </Button>
          }
        >
          Rewards need an address to be paid to. Setup takes a few minutes and starts with your recovery phrase.
        </EmptyState>
        {restart ? <ErrorNote error={restart} /> : null}
      </Page>
    );
  }
  const classical = data?.classical ?? null;
  const own = [address, state.wallet.classical_address].filter((a): a is string => a !== null);
  const balance = data?.account.balance ?? null;
  const spendable = data?.account.spendable ?? null;
  return (
    <Page
      title="Wallet"
      scene={{ kind: "seal" }}
      subtitle="Balance, receive and send. Payments are always reviewed before they leave."
      actions={
        <Badge icon="lock" tone="neutral">
          Secure area
        </Badge>
      }
    >
      <Vault className="dk-wallet" label="Wallet, secure area">
        <section className="dk-balance" aria-labelledby="dk-balance-label">
          <p className="dk-balance__label" id="dk-balance-label">
            Balance
          </p>
          {data ? (
            <p className="dk-balance__value" data-testid="balance">
              <Amount value={balance} size="lg" />
            </p>
          ) : error ? (
            <p className="dk-balance__value" data-testid="balance">
              <Amount value={null} size="lg" />
            </p>
          ) : (
            <Loading label="Reading the balance" height={56} />
          )}
          {data ? (
            <p className="dk-balance__sub tabular">
              {BigInt(data.account.balance).toLocaleString("en-US")} cygnets
              {spendable !== null && balance !== null && spendable < balance ? ` · ${swnm(spendable)} spendable now; newly mined rewards become spendable after they mature` : ""}
            </p>
          ) : null}
          {classicalHasFunds(classical) && classical ? (
            <Note icon="info" tone="info" testId="classical-balance">
              Also on your classical address: {swnm(classical.account.balance)}. It is still yours; see Advanced below to move it.
            </Note>
          ) : null}
          {error && !data ? (
            <ErrorNote
              tone="warning"
              error={error}
              action={
                <Button variant="secondary" size="sm" onClick={() => void reload()}>
                  Try again
                </Button>
              }
            />
          ) : null}
        </section>
        <div className="dk-wallet__grid">
          {state.wallet.exists ? (
            <Send state={state} onState={onState} account={data?.account ?? null} classical={classical?.account ?? null} costs={costs} />
          ) : (
            <Card title="Send">
              <p className="dk-muted">This computer only holds a payout address. Send from the wallet that owns it.</p>
            </Card>
          )}
          {state.wallet.exists && state.config.network === "testnet" ? <LinkCard state={state} /> : null}
          <Card title="Receive" description={state.wallet.exists ? "Your hybrid (quantum-resistant) address" : "The payout address of this computer"}>
            <div className="dk-receive">
              <Qr text={address} />
              <div className="dk-receive__text">
                <p className="dk-receive__address" data-testid="address">
                  {address}
                </p>
                <Hash value={address} kind="address" full={false} />
              </div>
            </div>
            {costs && state.wallet.exists ? (
              <p className="dk-muted" data-testid="hybrid-sentence">
                {hybridSentence(costs.hybrid, swnm(costs.hybrid.fee))}
              </p>
            ) : null}
            <Note icon="alert" tone="warning">
              Only send {state.config.network} SWNM to this address.
            </Note>
          </Card>
        </div>
        {state.wallet.exists && state.wallet.classical_address ? <AdvancedCard state={state} classical={classical} costs={costs} /> : null}
        <History own={own} txs={data ? mergeHistory(data.history, classical?.history ?? null) : null} failed={Boolean(error && !data)} />
      </Vault>
    </Page>
  );
}

/** The classical (version 0x00) account of the same phrase: its address and balance, a move to the hybrid address, the in-place conversion. */
function AdvancedCard({ state, classical, costs }: Pick<Props, "state"> & { classical: { address: string; account: Account } | null; costs: PaymentCosts | null }) {
  const address = state.wallet.classical_address ?? "";
  const [quote, setQuote] = useState<Quote | null>(null);
  const [sent, setSent] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const balance = classical?.account.balance ?? 0;
  return (
    <details className="dk-card dk-advanced" open={balance > 0 || undefined}>
      <summary>
        <span className="dk-card__title">Advanced: classical address</span>
        <Icon name="chevron-down" size={16} />
      </summary>
      <div className="dk-advanced__body">
        <p className="dk-muted">
          Your recovery phrase also gives a classical address (Ed25519 key alone), the kind earlier wallets created. Funds sent to it are still yours and are counted here. Your hybrid address above is the one to share.
        </p>
        <div className="dk-receive__text">
          <p className="dk-receive__address" data-testid="classical-address">
            {address}
          </p>
          <Hash value={address} kind="address" full={false} />
        </div>
        <p className="tabular dk-muted">{classical ? `Balance: ${swnm(classical.account.balance)}` : "Reading the balance…"}</p>
        {balance > 0 && !sent ? (
          state.wallet.unlocked ? (
            <div className="dk-stack">
              {quote ? (
                <p data-testid="sweep-quote">
                  Moves {swnm(BigInt(quote.amount))} to your hybrid address; network fee {swnm(BigInt(quote.fee))}.
                </p>
              ) : null}
              <div className="dk-row">
                <Button
                  variant={quote ? "secondary" : "primary"}
                  disabled={busy}
                  onClick={() => {
                    setError(null);
                    commands.sweepQuote().then(setQuote).catch((e: unknown) => setError(message(e)));
                  }}
                >
                  {quote ? "Check again" : "Move everything to the hybrid address"}
                </Button>
                {quote ? (
                  <SealPress
                    label={busy ? "Sending…" : "Seal and send"}
                    disabled={busy}
                    onPress={() => {
                      setBusy(true);
                      commands
                        .sweep()
                        .then((r) => setSent(r.id))
                        .catch((e: unknown) => setError(message(e)))
                        .finally(() => setBusy(false));
                    }}
                  />
                ) : null}
              </div>
            </div>
          ) : (
            <Note icon="lock">Unlock the wallet (in the Send card) to move these funds.</Note>
          )
        ) : null}
        {sent ? (
          <p role="status" className="dk-saved">
            <Icon name="check-circle" size={16} />
            <span>
              The network accepted the transaction: <span className="dk-break" data-testid="sweep-id">{sent}</span>
            </span>
          </p>
        ) : null}
        {error ? <ErrorNote error={error} /> : null}
        <QuantumCard state={state} costs={costs} />
      </div>
    </details>
  );
}

/** Testnet program (ADR 0147): says which mainnet address is to be paid for what this wallet earned on the testnet, by signing a short message. */
function LinkCard({ state }: { state: State }) {
  const c = state.config;
  const choices = [
    c.wallet_address ? { value: c.wallet_address, label: "Hybrid address (primary)" } : null,
    c.classical_address ? { value: c.classical_address, label: "Classical address" } : null,
  ].filter((x): x is { value: string; label: string } => x !== null);
  const preferred = choices.find((x) => x.value === c.payout_address)?.value ?? choices[0]?.value ?? "";
  const [from, setFrom] = useState(preferred);
  const [mainnet, setMainnet] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [result, setResult] = useState<LinkResult | null>(null);
  const typed = mainnet.trim();
  const problem = !typed ? null : /\s/.test(typed) ? "An address has no spaces. Copy it again from its owner." : !typed.startsWith("swnm1") ? "A mainnet address starts with swnm1 (not tswnm1)." : null;
  const sign = () => {
    setBusy(true);
    setError(null);
    commands
      .link(mainnet.trim(), from || null)
      .then(setResult)
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Card title="Testnet program" description="Link the address that earned test coins to the mainnet address you want to be paid on">
      <div className="dk-stack">
        <p className="dk-muted">
          The testnet program counts what each address earned and pays a share in mainnet SWNM under published rules. Nothing is sent: this signs a short message with your
          key and saves it as a file. Your recovery phrase never leaves this computer. It is not a promise of value.
        </p>
        {state.wallet.unlocked ? (
          <>
            {choices.length > 1 ? (
              <Select label="Testnet address that earned the coins" value={from} onChange={(e) => setFrom(e.target.value)} options={choices} />
            ) : null}
            <Input
              label="Mainnet address to be paid"
              mono
              value={mainnet}
              onChange={(e) => {
                setMainnet(e.target.value);
                setResult(null);
              }}
              error={problem ?? undefined}
              hint="Starts with swnm1. Create it in a mainnet wallet once one exists; you can sign again later."
            />
            <div>
              <Button variant="secondary" loading={busy} disabled={!mainnet.trim() || problem !== null} onClick={sign}>
                Sign the link
              </Button>
            </div>
          </>
        ) : (
          <p className="dk-muted">Unlock the wallet to sign.</p>
        )}
        {result ? (
          <p role="status" className="dk-saved">
            <Icon name="check-circle" size={16} />
            <span>
              Signed and saved: <span className="dk-break" data-testid="link-path">{result.path}</span>. Keep this file; the program page says where to send it when linking opens.
            </span>
          </p>
        ) : null}
        {error ? <ErrorNote error={error} /> : null}
      </div>
    </Card>
  );
}

/** Moves the wallet account to a hybrid Ed25519 + ML-DSA-65 key in two transactions, address unchanged (ADR 0134). */
function QuantumCard({ state, costs }: { state: State; costs: PaymentCosts | null }) {
  const [q, setQ] = useState<Quantum | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [done, setDone] = useState(false);
  const refresh = () => commands.quantum().then(setQ).catch((e: unknown) => setError(message(e)));
  useEffect(() => {
    if (state.wallet.unlocked) void refresh();
  }, [state.wallet.unlocked]);
  const title = <h3 className="dk-sub-title">Quantum protection of the classical address</h3>;
  if (!state.wallet.unlocked) {
    return (
      <div className="dk-stack dk-rule">
        {title}
        <p className="dk-muted">Unlock the wallet to see or change the protection of this account.</p>
      </div>
    );
  }
  if (!q) return <div className="dk-rule">{error ? <ErrorNote error={error} /> : <Loading label="Reading the account protection" height={48} />}</div>;
  const total = BigInt(q.create_fee) + BigInt(q.update_fee);
  if (q.phase === "hybrid") {
    return (
      <div className="dk-stack dk-rule">
        {title}
        <p>This account is protected by a hybrid key: an Ed25519 key and an ML-DSA-65 key (FIPS 204). A payment needs both signatures, so a future quantum computer that forges the Ed25519 half still cannot spend.</p>
        <p className="dk-muted">{costs ? `Your classical address did not change. ${hybridSentence(costs.hybrid, swnm(costs.hybrid.fee))}` : "Your classical address did not change."}</p>
        {done ? (
          <p role="status" className="dk-saved">
            <Icon name="check-circle" size={16} />
            <span>Done: your account is protected by a hybrid key.</span>
          </p>
        ) : null}
      </div>
    );
  }
  const convert = () => {
    setBusy(true);
    setError(null);
    commands
      .quantumConvert()
      .then(() => {
        setDone(true);
        setAsking(false);
        return refresh();
      })
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="dk-stack dk-rule">
      {title}
      <p>
        {q.phase === "created"
          ? "The conversion is half done: the first transaction is in the chain, the second is not. Finish it to be able to send again."
          : "Today this classical address is protected by an Ed25519 key alone. You can add an ML-DSA-65 key (FIPS 204) to it in place, so that a payment needs both signatures; or move your funds to the hybrid address above instead."}
      </p>
      {asking || q.phase === "created" ? (
        <>
          <ul className="dk-list">
            <li>Two transactions, about {swnm(Number(total))} of network fees in total.</li>
            <li>The classical address and your funds do not move.</li>
            {costs ? (
              <li>
                Each payment afterwards is about {kilobytes(costs.hybrid.bytes)} and costs about {swnm(costs.hybrid.fee)} of network fee.
              </li>
            ) : null}
            <li>Keep the app open until it says Done. If you close it, come back here and finish.</li>
            <li>The recovery phrase gives both keys; nothing else to save.</li>
          </ul>
          <div className="dk-row">
            <Button variant="primary" loading={busy} onClick={convert}>
              {busy ? "Converting (one or two blocks per step)…" : q.phase === "created" ? "Finish the conversion" : "Convert this account"}
            </Button>
            {q.phase === "created" || busy ? null : (
              <Button variant="ghost" onClick={() => setAsking(false)}>
                Cancel
              </Button>
            )}
          </div>
        </>
      ) : (
        <div>
          <Button variant="secondary" onClick={() => setAsking(true)}>
            Make the classical address quantum-resistant
          </Button>
        </div>
      )}
      {error ? <ErrorNote error={error} /> : null}
    </div>
  );
}

// ---- Send in three steps -------------------------------------------------------------------------------------------------

function Send({ state, onState, account, classical, costs }: Props & { account: Account | null; classical: Account | null; costs: PaymentCosts | null }) {
  const [step, setStep] = useState<SendStep>("details");
  const [from, setFrom] = useState<AccountKind>("hybrid");
  const [password, setPassword] = useState("");
  const [to, setTo] = useState("");
  const [amountText, setAmountText] = useState("");
  const [memo, setMemo] = useState("");
  const [quote, setQuote] = useState<Quote | null>(null);
  const [sent, setSent] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [unlockError, setUnlockError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [touched, setTouched] = useState(false);
  const source = from === "hybrid" ? account : classical;
  const draft = checkDraft({ to, amountText, memo }, source?.spendable ?? null);
  const toProblem = touched ? addressProblem(to, state.config.network) : null;
  const fromAddress = from === "hybrid" ? (state.wallet.address ?? "") : (state.wallet.classical_address ?? "");

  if (!state.wallet.unlocked) {
    return (
      <Card title="Send" description="Unlock the wallet to send. It locks again when you close the app.">
        <form
          className="dk-form"
          onSubmit={(e) => {
            e.preventDefault();
            setBusy(true);
            commands
              .unlock(password)
              .then((s) => {
                setPassword("");
                setUnlockError(null);
                onState(s);
              })
              .catch((err: unknown) => setUnlockError(message(err)))
              .finally(() => setBusy(false));
          }}
        >
          <Input label="Password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
          {unlockError ? <ErrorNote error={unlockError} /> : null}
          <div>
            <Button type="submit" variant="primary" loading={busy} disabled={!password}>
              {busy ? "Unlocking…" : "Unlock"}
            </Button>
          </div>
        </form>
      </Card>
    );
  }

  const reset = () => {
    setStep("details");
    setSent(null);
    setQuote(null);
    setTo("");
    setAmountText("");
    setMemo("");
    setTouched(false);
  };

  return (
    <Card title="Send" className="dk-send">
      <Steps steps={SEND_STEPS} current={stepNumber(step) - 1} label="Send steps" />
      {step === "details" ? (
        <form
          className="dk-form"
          onSubmit={(e) => {
            e.preventDefault();
            setTouched(true);
            if (!draft.ready || draft.amount === null) return;
            setError(null);
            setBusy(true);
            commands
              .quote(to, draft.amount, memo, from)
              .then((q) => {
                setQuote(q);
                setStep("review");
              })
              .catch((err: unknown) => setError(message(err)))
              .finally(() => setBusy(false));
          }}
        >
          <Input label="Recipient address" mono value={to} onChange={(e) => { setTo(e.target.value); setQuote(null); }} onBlur={() => setTouched(true)} error={toProblem ?? draft.errors.to} hint="The checksum is checked before signing. Hybrid and classical addresses are both accepted." />
          <Input label="Amount (SWNM)" inputMode="decimal" autoComplete="off" value={amountText} onChange={(e) => { setAmountText(e.target.value); setQuote(null); }} error={draft.errors.amount} hint={source ? `Spendable: ${swnm(source.spendable)}` : undefined} suffix="SWNM" />
          <Input label="Memo" optional value={memo} onChange={(e) => { setMemo(e.target.value); setQuote(null); }} error={draft.errors.memo} hint="Public: anyone can read it on the chain." />
          <details className="dk-details">
            <summary>Advanced: choose the account that pays</summary>
            <div className="dk-details__body">
              <Select
                label="Send from"
                value={from}
                onChange={(e) => {
                  setFrom(e.target.value as AccountKind);
                  setQuote(null);
                }}
                options={[
                  { value: "hybrid", label: "Hybrid address (default)" },
                  { value: "classical", label: "Classical address" },
                ]}
                hint={classical ? `Classical balance: ${swnm(classical.spendable)} spendable.` : undefined}
              />
            </div>
          </details>
          {costs ? (
            <p className="dk-muted" data-testid="fee-note">
              {from === "hybrid"
                ? `A payment from the hybrid address is about ${kilobytes(costs.hybrid.bytes)}: network fee ${swnm(costs.hybrid.fee)}, 10 cygnets per byte.`
                : `A payment from the classical address is about ${kilobytes(costs.classical.bytes)}: network fee ${swnm(costs.classical.fee)} (more once the account is converted in place).`}
            </p>
          ) : null}
          {error ? <ErrorNote error={error} /> : null}
          <div className="dk-onb__actions">
            <Button type="submit" variant="primary" loading={busy} disabled={!draft.ready}>
              Review payment
            </Button>
          </div>
        </form>
      ) : null}
      {step === "review" && quote ? (
        <div className="dk-stack" data-testid="review">
          <h3 className="dk-sub-title">Review the payment</h3>
          <Facts rows={reviewRows({ from: fromAddress, kind: from, to, quote, memo })} className="dk-facts--review" />
          <Note icon="alert" tone="warning">
            {IRREVERSIBLE}
          </Note>
          {error ? <ErrorNote error={error} /> : null}
          <div className="dk-row">
            <Button variant="secondary" disabled={busy} onClick={() => setStep("details")}>
              Edit
            </Button>
            <SealPress
              label={busy ? "Sending…" : "Seal and send"}
              disabled={busy || draft.amount === null}
              onPress={() => {
                if (draft.amount === null) return;
                setBusy(true);
                setError(null);
                commands
                  .send(to, draft.amount, memo, from)
                  .then((r) => {
                    setSent(r.id);
                    setStep("sent");
                  })
                  .catch((err: unknown) => setError(message(err)))
                  .finally(() => setBusy(false));
              }}
            />
          </div>
        </div>
      ) : null}
      {step === "sent" && sent ? (
        <div className="dk-stack" role="status">
          <h3 className="dk-sub-title">
            <Icon name="check-circle" size={20} /> Sealed and sent
          </h3>
          <p>The network accepted the transaction. It appears in your history once a block includes it.</p>
          <div data-testid="sent-id">
            <Hash value={sent} kind="transaction" full />
          </div>
          <div>
            <Button variant="primary" onClick={reset}>
              New payment
            </Button>
          </div>
        </div>
      ) : null}
    </Card>
  );
}

// ---- History ---------------------------------------------------------------------------------------------------------------

function History({ own, txs, failed }: { own: string[]; txs: Tx[] | null; failed: boolean }) {
  const columns: Column<Tx>[] = [
    { id: "height", header: "Height", numeric: true, width: "7rem", cell: (t) => t.height.toLocaleString("en-US") },
    {
      id: "direction",
      header: "Type",
      width: "9rem",
      cell: (t) => {
        if (t.kind !== "transfer") return <Badge>{t.kind}</Badge>;
        const d = directionOf(t, own);
        return (
          <Badge icon={d === "Received" ? "receive" : d === "Sent" ? "send" : "refresh"} tone={d === "Received" ? "success" : "neutral"}>
            {d}
          </Badge>
        );
      },
    },
    {
      id: "party",
      header: "Counterparty",
      cell: (t) => {
        const d = directionOf(t, own);
        const party = d !== "Received" ? t.recipient : t.sender;
        return party ? <Hash value={party} kind="address" /> : "—";
      },
    },
    {
      id: "amount",
      header: "Amount",
      numeric: true,
      cell: (t) => {
        if (t.amount === null) return "—";
        const d = directionOf(t, own);
        return d === "Moved" ? <Amount value={t.amount} /> : <Amount value={d === "Sent" ? -t.amount : t.amount} delta />;
      },
    },
    { id: "id", header: "Transaction", width: "12rem", cell: (t) => <Hash value={t.id} kind="transaction" /> },
  ];
  return (
    <Card title="History" description="Payments in and out of both of your addresses, newest first.">
      {failed ? (
        <p className="dk-muted">The history could not be read. It appears here as soon as the connection is back.</p>
      ) : txs === null ? (
        <Loading label="Reading the history" height={120} />
      ) : (
        <Table
          caption="Transaction history"
          hideCaption
          columns={columns}
          rows={txs}
          getRowId={(t) => t.id}
          density="compact"
          maxHeight="22rem"
          empty={
            <EmptyState title="No transactions yet" icon="inbox">
              Rewards and payments appear here once a block includes them.
            </EmptyState>
          }
        />
      )}
    </Card>
  );
}
