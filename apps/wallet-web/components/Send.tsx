"use client";
// Send in three steps (recipient, amount, review) and a result that says what happened: sending, pending, confirmed or
// not sent. The fee is the node's rule applied to this exact transaction, shown before anything is signed.
import { useEffect, useMemo, useRef, useState } from "react";

import { ago, swnm } from "@swanomaly/ui";
import { Amount, Badge, Banner, Button, Hash, Icon, Input, ProofStatus, Segmented, formatAmount } from "@swanomaly/ui/components";
import { SealPress, recentRecipients } from "@swanomaly/ui/wallet";
import {
  BASE_FEE_PER_BYTE,
  CHAIN_ID,
  MEMO_MAX,
  checkAmount,
  checkRecipient,
  conversionPhase,
  LOCKED_NOTE,
  kilobytes,
  minimumFee,
  paymentCost,
  signTransfer,
  spenderFor,
  sweepAmount,
  toHex,
  transactionId,
} from "@swanomaly/wallet";

import { parseSwnm } from "../lib/amount.ts";
import { useActive } from "../lib/active.tsx";
import { broadcast } from "../lib/api.ts";
import { classicalUsed, friendly, useChain } from "../lib/chain.tsx";
import { addressPrefix } from "../lib/network.ts";
import { outbox, pendingNonce } from "../lib/outbox.ts";
import { type View, hrefOf } from "../lib/route.ts";
import { useRows } from "./Activity.tsx";
import { AddressBlock, Card, Fact, KIND_ICON, KIND_LABEL, KIND_SHORT, PageTitle, StatusMark, Stepper, Timeline, shortAddress } from "./bits.tsx";
import { HybridSentence } from "./Hybrid.tsx";
import type { Session } from "./Wallet.tsx";

type Step = "recipient" | "amount" | "review" | "result";
interface Summary {
  amount: bigint;
  fee: bigint;
  to: string;
}
type Result = { kind: "sending"; summary: Summary } | { kind: "sent"; id: string; at: number; summary: Summary } | { kind: "failed"; reason: string; summary: Summary };

const STEPS: { id: Exclude<Step, "result">; label: string }[] = [
  { id: "recipient", label: "Recipient" },
  { id: "amount", label: "Amount" },
  { id: "review", label: "Review" },
];

export function Send({ session, go }: { session: Session; go: (v: View) => void }) {
  const chain = useChain();
  const { accounts, network } = session;
  const chainId = CHAIN_ID[network];
  const [step, setStep] = useState<Step>("recipient");
  const [to, setTo] = useState("");
  const [toTouched, setToTouched] = useState(false);
  const [amountText, setAmountText] = useState("");
  const [memo, setMemo] = useState("");
  const [showMemo, setShowMemo] = useState(false);
  const { kind: from, set: setFrom } = useActive();
  const rows = useRows(session);
  const recent = useMemo(() => recentRecipients(rows ?? []), [rows]);
  const [result, setResult] = useState<Result | null>(null);
  const [pasteNote, setPasteNote] = useState<string | null>(null);

  const acct = from === "hybrid" ? chain.hybrid : chain.classical;
  const classicalFunds = chain.classical?.spendable ?? 0;
  const hybridFunds = chain.hybrid?.spendable ?? 0;
  const onlyClassical = classicalFunds > 0 && hybridFunds === 0 && from === "hybrid";

  // After an in-place conversion (ADR 0134) the classical account's policy holds the hybrid key alone: payments carry the
  // hybrid signature. Between the two conversion steps neither key alone can sign.
  const phase =
    from === "classical" && chain.classical && chain.classicalTxs ? conversionPhase(chain.classical.multisig, chain.classicalTxs.filter((t) => t.sender === accounts.classical.address)) : "none";
  const spender = spenderFor(accounts, from, phase);
  const fromAddress = accounts[from].address;

  const recipient = checkRecipient(to, network);
  const own = recipient.state === "ok" && (recipient.address === accounts.hybrid.address || recipient.address === accounts.classical.address);
  const amount = parseSwnm(amountText);
  const memoBytes = useMemo(() => new TextEncoder().encode(memo), [memo]);
  const nonce = acct ? Math.max(acct.nonce, pendingNonce.get(fromAddress) ?? 0) : null;

  // The fee is the node's rule applied to this transaction (10 cygnets per byte of the signed size); the amount does not change it.
  const recipientAddress = recipient.state === "ok" ? recipient.address : null;
  const fee = useMemo(() => {
    if (!spender || recipient.state !== "ok" || memoBytes.length > MEMO_MAX) return null;
    return minimumFee({ chainId, sender: spender.sender, nonce: BigInt(nonce ?? 0), to: recipient.bytes, amount: 1n, memo: memoBytes }, spender.scheme);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [from, phase, recipientAddress, memoBytes, nonce, chainId]);
  const cost = paymentCost(spender?.scheme ?? "hybrid", chainId);
  const spendable = acct ? BigInt(acct.spendable) : null;
  const check = checkAmount(amount, amountText.trim() !== "", spendable, fee ?? cost.fee);
  const max = spendable !== null ? sweepAmount(spendable, fee ?? cost.fee) : null;
  const draft =
    spender && recipient.state === "ok" && check.state === "ok" && nonce !== null && fee !== null && memoBytes.length <= MEMO_MAX
      ? { chainId, sender: spender.sender, nonce: BigInt(nonce), to: recipient.bytes, amount: check.amount, memo: memoBytes }
      : null;
  const total = draft && fee !== null ? draft.amount + fee : null;
  const immature = acct ? acct.balance - acct.spendable : 0;
  const offline = chain.error !== null;

  const title = useRef<HTMLHeadingElement>(null);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) first.current = false;
    else title.current?.focus({ preventScroll: true });
  }, [step]);

  const send = async () => {
    if (!draft || fee === null || !spender) return;
    const summary = { amount: draft.amount, fee, to: recipient.state === "ok" ? recipient.address : "" };
    setResult({ kind: "sending", summary });
    setStep("result");
    try {
      const tx = { ...draft, fee };
      const raw = toHex(signTransfer(tx, spender.signer));
      const res = await broadcast(raw);
      if (res.id !== toHex(transactionId(tx))) throw new Error("the node returned another transaction id");
      pendingNonce.set(fromAddress, Number(tx.nonce) + 1);
      outbox.add({ id: res.id, from: fromAddress, to: summary.to, amount: Number(tx.amount), fee: Number(fee), at: Date.now(), raw });
      setResult({ kind: "sent", id: res.id, at: Date.now(), summary });
      chain.refresh();
    } catch (e) {
      setResult({ kind: "failed", reason: e instanceof Error ? e.message : "the transaction was refused", summary });
    }
  };

  const reset = () => {
    setStep("recipient");
    setTo("");
    setToTouched(false);
    setAmountText("");
    setMemo("");
    setShowMemo(false);
    setResult(null);
  };

  const paste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      setTo(text);
      setToTouched(true);
      setPasteNote(text.trim() ? null : "The clipboard is empty.");
    } catch {
      setPasteNote("This browser did not allow reading the clipboard. Paste with Ctrl+V or Cmd+V instead.");
    }
  };

  /* ---- result ---- */
  if (step === "result" && result) {
    return <SendResult result={result} session={session} onRetry={() => setStep("review")} onEdit={() => setStep("amount")} onDone={() => { reset(); go("home"); }} onActivity={(id) => { reset(); window.location.hash = hrefOf("activity", id); }} />;
  }

  const recipientMessage = recipient.state === "invalid" && (toTouched || to.trim().length >= 40) ? recipient.message : undefined;
  const after = spendable !== null && total !== null && total <= spendable ? spendable - total : null;
  const prefix = addressPrefix(network);

  return (
    <>
      <PageTitle focus={false} lead="Three short steps. You see the exact fee and the full address before anything is sent.">
        Send
      </PageTitle>
      <div className="w-send">
        <div className="w-flow">
          <Stepper steps={STEPS.map((s) => s.label)} current={step === "result" ? STEPS.length : STEPS.findIndex((s) => s.id === step)} label="Steps of the payment" />

          {step === "recipient" ? (
            <Card>
              <h2 ref={title} tabIndex={-1} className="w-card__title">Who are you paying?</h2>
              <form
                className="w-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  setToTouched(true);
                  if (recipient.state === "ok") setStep("amount");
                }}
              >
                <Input
                  label="Recipient address"
                  mono
                  size="lg"
                  autoCapitalize="none"
                  autoCorrect="off"
                  value={to}
                  onChange={(e) => {
                    setTo(e.target.value);
                    setPasteNote(null);
                  }}
                  onBlur={() => setToTouched(true)}
                  hint={`A ${network} address, starting with ${prefix}. The checksum is checked as you type.`}
                  error={recipientMessage}
                  suffix={
                    <button type="button" className="w-inline-btn" onClick={() => void paste()}>
                      <Icon name="copy" size={16} /> Paste
                    </button>
                  }
                />
                {pasteNote ? <p className="w-muted" role="status">{pasteNote}</p> : null}
                {recipient.state === "empty" && recent.length > 0 ? (
                  <div className="w-recent" data-testid="recent">
                    <span className="w-eyebrow">Paid recently</span>
                    <ul>
                      {recent.map((a) => (
                        <li key={a}>
                          <button type="button" className="w-chipbtn" onClick={() => { setTo(a); setToTouched(true); }}>
                            <Icon name="clock" size={16} />
                            <span className="w-chipbtn__addr">{shortAddress(a)}</span>
                          </button>
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
                {recipient.state === "ok" ? (
                  <div className="w-recognised" data-kind={recipient.kind} data-testid="recipient-kind">
                    <Badge tone={recipient.kind === "hybrid" ? "success" : "neutral"} icon={KIND_ICON[recipient.kind]}>
                      {KIND_LABEL[recipient.kind]}
                    </Badge>
                    <p className="w-muted">
                      {recipient.kind === "hybrid"
                        ? "Valid. Funds sent here are protected by two keys, one of them quantum-resistant."
                        : "Valid. This is a classical address: it can receive payments, and its Ed25519 key is not quantum-resistant."}
                    </p>
                    <AddressBlock address={recipient.address} />
                    {own ? <p className="w-muted">This is one of your own addresses.</p> : null}
                  </div>
                ) : null}
                <div className="w-actions w-actions--end">
                  <Button type="submit" variant="primary" size="lg" disabled={recipient.state !== "ok"} iconEnd="arrow-right">
                    Continue
                  </Button>
                </div>
              </form>
            </Card>
          ) : null}

          {step === "amount" && recipient.state === "ok" ? (
            <Card>
              <h2 ref={title} tabIndex={-1} className="w-card__title">How much?</h2>
              <div className="w-payee">
                <span className="w-muted">To</span>
                <Hash value={recipient.address} kind="address" head={10} tail={6} copyable={false} />
                <Badge tone={recipient.kind === "hybrid" ? "success" : "neutral"}>{recipient.kind === "hybrid" ? "Hybrid" : "Classical"}</Badge>
                <button type="button" className="w-link" onClick={() => setStep("recipient")}>
                  Change
                </button>
              </div>
              <form
                className="w-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (draft) setStep("review");
                }}
              >
                {from === "classical" && !spender ? (
                  <Banner tone="warning" title="Finish the conversion first">The conversion of the classical address to a quantum-resistant key is half done. Finish it in Settings, under Advanced, before sending from it.</Banner>
                ) : null}
                {onlyClassical ? (
                  <Banner
                    tone="warning"
                    title="Your funds are on your classical address"
                    action={
                      <Button size="sm" variant="secondary" onClick={() => setFrom("classical")}>
                        Send from it
                      </Button>
                    }
                  >
                    Your hybrid address has nothing to spend. You can send from the classical address, or move the funds to your hybrid address in Settings.
                  </Banner>
                ) : null}
                <div className="w-from" data-testid="from">
                  <span className="w-muted">From</span>
                  {classicalUsed(chain.classical) ? (
                    <Segmented
                      label="Send from"
                      size="sm"
                      value={from}
                      onChange={(v) => setFrom(v === "classical" ? "classical" : "hybrid")}
                      options={[
                        { value: "hybrid", label: `Hybrid${chain.hybrid ? ` · ${swnm(chain.hybrid.spendable)}` : ""}` },
                        { value: "classical", label: `Classical${chain.classical ? ` · ${swnm(chain.classical.spendable)}` : ""}` },
                      ]}
                    />
                  ) : (
                    <span className="w-from__one">
                      <Icon name={KIND_ICON.hybrid} size={16} /> Your hybrid address <span className="w-muted">{shortAddress(fromAddress)}</span>
                    </span>
                  )}
                </div>
                <Input
                  label="Amount"
                  size="lg"
                  inputMode="decimal"
                  autoComplete="off"
                  value={amountText}
                  onChange={(e) => setAmountText(e.target.value)}
                  suffix="SWNM"
                  className="w-amount-input"
                  error={
                    check.state === "invalid"
                      ? "Enter an amount such as 12.5, with at most 8 decimals."
                      : check.state === "too_much"
                        ? check.max === null
                          ? "Your spendable balance does not cover the network fee."
                          : `You can send at most ${formatAmount(check.max)} right now: the network fee is added to the amount.`
                        : undefined
                  }
                />
                {immature > 0 ? (
                  <p className="w-muted" data-testid="immature">
                    {swnm(immature)} of your balance cannot be spent yet. {LOCKED_NOTE}
                  </p>
                ) : null}
                <div className="w-avail">
                  <span className="w-muted" data-testid="available">
                    {acct ? <>Available: {swnm(acct.spendable)}</> : "Reading your balance…"}
                  </span>
                  <Button variant="ghost" size="sm" disabled={max === null} onClick={() => max !== null && setAmountText(plain(max))}>
                    Send the maximum
                  </Button>
                </div>
                <div className="w-fee" data-testid="fee">
                  <div className="w-fee__row">
                    <span>Network fee</span>
                    <span className="w-fee__value">
                      <Amount value={fee ?? cost.fee} />
                    </span>
                  </div>
                  <p className="w-muted">
                    {spender?.scheme === "ed25519"
                      ? `A classical payment is about ${kilobytes(cost.bytes)}: ${Number(cost.fee / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte.`
                      : `${Number((fee ?? cost.fee) / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte, set by the network and paid on top of the amount.`}
                  </p>
                  {after !== null ? (
                    <p className="w-fee__after" data-testid="after">
                      After this payment you can still spend <strong>{swnm(after)}</strong>.
                    </p>
                  ) : null}
                </div>
                {spender?.scheme === "hybrid" ? <HybridSentence chainId={chainId} boxed /> : null}
                {spender?.scheme === "ed25519" ? (
                  <p className="w-muted" data-testid="classical-note">
                    This payment is signed with the classical Ed25519 key alone: it is small (about {kilobytes(cost.bytes)}, fee about {swnm(cost.fee)}) but it is not quantum-resistant.
                  </p>
                ) : null}

                {showMemo ? (
                  <Input label="Note" optional value={memo} onChange={(e) => setMemo(e.target.value)} hint="Public: anyone can read it on the chain." error={memoBytes.length > MEMO_MAX ? `At most ${MEMO_MAX} bytes.` : undefined} />
                ) : (
                  <button type="button" className="w-link w-link--start" onClick={() => setShowMemo(true)}>
                    <Icon name="plus" size={16} /> Add a public note
                  </button>
                )}

                <div className="w-actions">
                  <Button variant="secondary" size="lg" iconStart="arrow-left" onClick={() => setStep("recipient")}>
                    Back
                  </Button>
                  <Button type="submit" variant="primary" size="lg" disabled={!draft} iconEnd="arrow-right">
                    Review
                  </Button>
                </div>
              </form>
            </Card>
          ) : null}

          {step === "review" && draft && recipient.state === "ok" && fee !== null && total !== null && spender ? (
            <Card className="w-review" lift>
              <h2 ref={title} tabIndex={-1} className="w-card__title">Review and send</h2>
              <div className="w-review__amount">
                <span className="w-muted">You send</span>
                <Amount value={draft.amount} size="lg" className="w-review__fig" />
              </div>
              <div className="w-review__to">
                <div className="w-review__label">
                  <span>To</span>
                  <Badge tone={recipient.kind === "hybrid" ? "success" : "neutral"} icon={KIND_ICON[recipient.kind]}>
                    {KIND_LABEL[recipient.kind]}
                  </Badge>
                </div>
                <AddressBlock address={recipient.address} check testId="review-to" />
                <p className="w-muted">Compare the first and the last group with the address you were given. They are underlined.</p>
              </div>
              <dl className="w-facts">
                <Fact label="From">
                  <span>{from === "hybrid" ? "Your hybrid address" : "Your classical address"}</span>
                </Fact>
                <Fact label="Amount">
                  <Amount value={draft.amount} />
                </Fact>
                <Fact label="Network fee">
                  <span className="w-stack">
                    <Amount value={fee} />
                    <span className="w-muted" data-testid="review-fee">
                      {Number(fee / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte
                    </span>
                  </span>
                </Fact>
                <Fact label="Total taken from your balance" strong>
                  <Amount value={total} />
                </Fact>
                <Fact label="Signature">{spender.scheme === "hybrid" ? "Hybrid: Ed25519 and ML-DSA-65" : "Ed25519 only (not quantum-resistant)"}</Fact>
                {memo ? <Fact label="Public note">{memo}</Fact> : null}
              </dl>
              <Banner tone="warning" title="This cannot be undone">Once a block includes the payment it cannot be cancelled or reversed. Check the address, the amount and the fee before you send.</Banner>
              {offline ? <Banner tone="danger" title="No connection">{friendly(chain.error)} Sending is paused until the connection is back.</Banner> : null}
              <SealPress label={`Hold to send ${formatAmount(draft.amount)}`} disabled={offline || (spendable !== null && total > spendable)} onSeal={() => void send()} data-testid="confirm-send" />
              <div className="w-actions w-actions--center">
                <Button variant="ghost" size="md" iconStart="arrow-left" onClick={() => setStep("amount")}>
                  Edit the payment
                </Button>
              </div>
            </Card>
          ) : null}
        </div>

        <aside className="w-sum" aria-label="Payment summary" data-step={step}>
          <h2 className="w-sum__title">Your payment</h2>
          <dl className="w-sum__list">
            <div>
              <dt>From</dt>
              <dd>
                {KIND_SHORT[from]} <span className="w-muted">{shortAddress(fromAddress)}</span>
              </dd>
            </div>
            <div>
              <dt>To</dt>
              <dd>{recipient.state === "ok" ? <span className="w-sum__mono">{shortAddress(recipient.address)}</span> : <span className="w-muted">Not chosen yet</span>}</dd>
            </div>
            <div>
              <dt>Amount</dt>
              <dd>{draft ? <Amount value={draft.amount} /> : <span className="w-muted">Not entered yet</span>}</dd>
            </div>
            <div>
              <dt>Network fee</dt>
              <dd>{fee !== null ? <Amount value={fee} /> : <span className="w-muted">Shown once you choose who to pay</span>}</dd>
            </div>
            <div data-strong="">
              <dt>Total</dt>
              <dd>{total !== null ? <Amount value={total} /> : <span className="w-muted">—</span>}</dd>
            </div>
          </dl>
          <p className="w-sum__safe">
            <Icon name="shield-check" size={16} /> Signed on this device. Nothing leaves it until you hold the button.
          </p>
        </aside>
      </div>
    </>
  );
}

/** A plain SWNM string for the amount field. */
function plain(cygnets: bigint): string {
  const frac = (cygnets % 100_000_000n).toString().padStart(8, "0").replace(/0+$/, "");
  return `${cygnets / 100_000_000n}${frac ? `.${frac}` : ""}`;
}

/* ---------- Result ---------- */

function SendResult({ result, session, onRetry, onEdit, onDone, onActivity }: { result: Result; session: Session; onRetry: () => void; onEdit: () => void; onDone: () => void; onActivity: (id: string) => void }) {
  const rows = useRows(session);
  const id = result.kind === "sent" ? result.id : null;
  const row = id ? (rows?.find((r) => r.id === id) ?? null) : null;
  const confirmed = row !== null && !row.pending;
  const state = result.kind === "failed" ? "failed" : result.kind === "sending" ? "sending" : confirmed ? "confirmed" : "pending";
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (state !== "pending") return;
    const t = window.setInterval(() => setNow(Date.now()), 5_000);
    return () => window.clearInterval(t);
  }, [state]);
  const slow = state === "pending" && result.kind === "sent" && now - result.at > 120_000;
  const h = useRef<HTMLHeadingElement>(null);
  useEffect(() => h.current?.focus({ preventScroll: true }), [state]);

  const { amount, fee, to: toAddress } = result.summary;
  const heading = { sending: "Sending your payment", pending: "Payment sent to the network", confirmed: "Payment confirmed", failed: "Payment not sent" }[state];
  return (
    <>
      <PageTitle focus={false}>Send</PageTitle>
      <div className="w-flow">
        <Card className="w-result" tone={state === "failed" ? "danger" : undefined}>
          <StatusMark state={state} />
          <h2 ref={h} tabIndex={-1} className="w-result__title">
            {heading}
          </h2>
          <div role="status" className="w-result__status" data-testid="payment-state" data-state={state}>
            {state === "sending" ? <ProofStatus status="pending" label="Signing and sending" /> : null}
            {state === "pending" ? <ProofStatus status={slow ? "stale" : "pending"} label={slow ? "Taking longer than usual" : "Pending"} /> : null}
            {state === "confirmed" ? <ProofStatus status="verified" label={`Confirmed${row?.confirmations ? ` · ${row.confirmations} confirmation${row.confirmations === 1 ? "" : "s"}` : ""}`} /> : null}
            {state === "failed" ? <ProofStatus status="rejected" label="Not sent" /> : null}
          </div>
          {state === "sending" ? <p className="w-muted">Signing with both keys and handing the payment to the network. Keep this page open.</p> : null}
          {state === "pending" ? (
            <p className="w-muted">
              The network accepted your payment. It is confirmed when a block includes it: a block comes about every two minutes, sometimes sooner, sometimes much later. {slow ? "It is taking longer than usual; you do not need to send it again. " : ""}Keep this page open: while it is unlocked, the wallet hands the payment to the network again if it is still waiting. This page updates by itself.
            </p>
          ) : null}
          {state === "confirmed" ? <p className="w-muted">A block includes your payment{row?.height ? ` (block ${row.height.toLocaleString("en-US")})` : ""}. Each later block makes it harder to undo.</p> : null}
          {state === "failed" && result.kind === "failed" ? (
            <>
              <p className="w-muted">
                Nothing was sent and your balance did not change. Check your connection, then try again. If it keeps failing, restart the wallet and check the amount and the address.
              </p>
              <details className="w-details">
                <summary>Technical detail</summary>
                <div className="w-details__body">
                  <code className="w-code">{result.reason}</code>
                </div>
              </details>
            </>
          ) : null}

          {state !== "failed" ? (
            <Timeline
              label="Progress of your payment"
              items={[
                { label: "Signed on this device", detail: "Your keys never left it", state: state === "sending" ? "current" : "done" },
                { label: "Accepted by the network", state: state === "sending" ? "todo" : "done" },
                { label: confirmed ? "Included in a block" : "Waiting for a block", detail: row?.height ? `Block ${row.height.toLocaleString("en-US")}` : undefined, state: state === "confirmed" ? "done" : state === "pending" ? "current" : "todo" },
              ]}
            />
          ) : null}

          {state !== "failed" ? (
            <dl className="w-facts">
              <Fact label="Amount">
                <Amount value={amount} />
              </Fact>
              <Fact label="Network fee">
                <Amount value={fee} />
              </Fact>
              <Fact label="To">
                <Hash value={toAddress} kind="address" head={10} tail={6} />
              </Fact>
              {id ? (
                <Fact label="Transaction ID">
                  <Hash value={id} kind="transaction" data-testid="sent-id" />
                </Fact>
              ) : null}
            </dl>
          ) : null}

          <div className="w-actions w-actions--center">
            {state === "failed" ? (
              <>
                <Button variant="secondary" size="lg" onClick={onEdit}>
                  Edit payment
                </Button>
                <Button variant="primary" size="lg" onClick={onRetry}>
                  Try again
                </Button>
              </>
            ) : state === "sending" ? null : (
              <>
                {id ? (
                  <Button variant="secondary" size="lg" onClick={() => onActivity(id)}>
                    View in activity
                  </Button>
                ) : null}
                <Button variant="primary" size="lg" onClick={onDone}>
                  Done
                </Button>
              </>
            )}
          </div>
          {state === "pending" && result.kind === "sent" ? <span className="swn-sr">Sent {ago(result.at / 1000)}</span> : null}
        </Card>
      </div>
    </>
  );
}
