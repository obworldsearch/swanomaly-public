// Send in three steps (recipient, amount, review) and a result that says what happened: sending, pending, confirmed or not
// sent. The fee is the node's rule applied to this exact transaction, shown before anything is signed.
import * as Clipboard from "expo-clipboard";
import { useEffect, useMemo, useState } from "react";
import { Pressable, Text, View } from "react-native";

import { parseSwnm, plainSwnm, swnm } from "@swanomaly/ui";
import {
  type AccountKind,
  BASE_FEE_PER_BYTE,
  CHAIN_ID,
  MEMO_MAX,
  SLOW_AFTER_MS,
  checkAmount,
  checkRecipient,
  conversionPhase,
  kilobytes,
  minimumFee,
  paymentCost,
  signTransfer,
  spenderFor,
  sweepAmount,
  toHex,
  transactionId,
} from "@swanomaly/wallet";

import { useRows } from "./Activity.tsx";
import { api } from "./api.ts";
import { ExactAmount, HybridNote, Mono } from "./bits.tsx";
import { friendly, useChain } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { money } from "./money.ts";
import { Rise } from "./motion.tsx";
import { outbox, pendingNonce } from "./outbox.ts";
import { confirmWithBiometrics } from "./platform.ts";
import { Scanner } from "./Scanner.tsx";
import { StatusMark, StatusPill } from "./status.tsx";
import { usePalette } from "./theme.ts";
import { NOT_CONFIRMED, recipientHint } from "./words.ts";
import { BlockSeal } from "./wow.tsx";
import { AddressChunks, Badge, Banner, Body, Button, Card, Details, Fact, Field, H1, Segmented, Stepper } from "./ui.tsx";

type Step = "recipient" | "amount" | "review" | "result";
interface Summary {
  scheme: "hybrid" | "ed25519";
  amount: bigint;
  fee: bigint;
  to: string;
}
type Result = { kind: "sending"; summary: Summary } | { kind: "sent"; id: string; at: number; summary: Summary } | { kind: "failed"; reason: string; summary: Summary };
const STEPS = ["Recipient", "Amount", "Review"] as const;
const KIND_LABEL = { hybrid: "Hybrid address", classical: "Classical address" } as const;

export function Send({ ctx, onClose, onActivity }: { ctx: Ctx; onClose: () => void; onActivity: (id: string) => void }) {
  const p = usePalette();
  const chain = useChain();
  const { accounts, network } = ctx;
  const chainId = CHAIN_ID[network];
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const [step, setStep] = useState<Step>("recipient");
  const [to, setTo] = useState("");
  const [toTouched, setToTouched] = useState(false);
  const [amountText, setAmountText] = useState("");
  const [memo, setMemo] = useState("");
  const [from, setFrom] = useState<AccountKind>(ctx.account);
  const [touched, setTouched] = useState(ctx.account === "classical");
  const [result, setResult] = useState<Result | null>(null);
  const [scanning, setScanning] = useState(false);
  const [pasteNote, setPasteNote] = useState<string | null>(null);
  const [refused, setRefused] = useState(false);

  const acct = from === "hybrid" ? chain.hybrid : chain.classical;
  const classicalFunds = chain.classical?.spendable ?? 0;
  const hybridFunds = chain.hybrid?.spendable ?? 0;
  // Funds only on the classical address: show the source choice open so they are not hidden.
  useEffect(() => {
    if (!touched && classicalFunds > 0 && hybridFunds === 0) setFrom("classical");
  }, [touched, classicalFunds, hybridFunds]);

  // After an in-place conversion (ADR 0134) the classical account's policy holds the hybrid key alone: payments carry the
  // hybrid signature. Between the two conversion steps neither key alone can sign.
  const phase = from === "classical" && chain.classical && chain.classicalTxs ? conversionPhase(chain.classical.multisig, chain.classicalTxs.filter((t) => t.sender === accounts.classical.address)) : "none";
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
  const offline = chain.error !== null;

  const send = async () => {
    if (!draft || fee === null || !spender) return;
    const summary = { scheme: spender.scheme, amount: draft.amount, fee, to: recipient.state === "ok" ? recipient.address : "" };
    setRefused(false);
    if (!(await confirmWithBiometrics("Send SWNM"))) return setRefused(true);
    setResult({ kind: "sending", summary });
    setStep("result");
    try {
      const tx = { ...draft, fee };
      const raw = toHex(signTransfer(tx, spender.signer));
      const res = await a.broadcast(raw);
      if (res.id !== toHex(transactionId(tx))) throw new Error("the node returned another transaction id");
      pendingNonce.set(fromAddress, Number(tx.nonce) + 1);
      outbox.add({ id: res.id, from: fromAddress, to: summary.to, amount: Number(tx.amount), fee: Number(fee), at: Date.now(), raw });
      setResult({ kind: "sent", id: res.id, at: Date.now(), summary });
      chain.refresh();
    } catch (e) {
      setResult({ kind: "failed", reason: e instanceof Error ? e.message : "the transaction was refused", summary });
    }
  };

  const paste = async () => {
    try {
      const text = await Clipboard.getStringAsync();
      setTo(text);
      setToTouched(true);
      setPasteNote(text.trim() ? null : "The clipboard is empty.");
    } catch {
      setPasteNote("The clipboard could not be read. Paste into the field instead.");
    }
  };

  if (step === "result" && result) return <SendResult ctx={ctx} result={result} onRetry={() => setStep("review")} onEdit={() => setStep("amount")} onDone={onClose} onActivity={onActivity} />;

  const recipientMessage = recipient.state === "invalid" && (toTouched || to.trim().length >= 40) ? recipient.message : undefined;
  const current = STEPS.indexOf(step === "recipient" ? "Recipient" : step === "amount" ? "Amount" : "Review");

  return (
    <Rise>
      <Button kind="ghost" icon="left" label="Home" onPress={onClose} />
      <H1 lead="Three short steps. You see the exact fee and the full address before anything is sent.">Send</H1>
      <Stepper steps={STEPS} current={current} label="Steps of the payment" />

      {step === "recipient" ? (
        <Card title="Who are you paying?">
          {scanning ? (
            <Scanner
              network={network}
              accept="address"
              onResult={(r) => {
                if (r.kind === "address") {
                  setTo(r.address);
                  setToTouched(true);
                  if (r.amount) setAmountText(r.amount);
                }
                setScanning(false);
              }}
              onCancel={() => setScanning(false)}
            />
          ) : (
            <View style={{ flexDirection: "row", gap: 12 }}>
              <Button grow kind="secondary" icon="scan" label="Scan QR" onPress={() => setScanning(true)} testID="scan-address" />
              <Button grow kind="secondary" icon="copy" label="Paste" onPress={() => void paste()} testID="paste-address" />
            </View>
          )}
          <Field label="Recipient address" mono value={to} onChangeText={(t) => { setTo(t); setPasteNote(null); }} onBlur={() => setToTouched(true)} hint={recipientHint(network)} error={recipientMessage} testID="send-to" multiline rows={3} />
          {pasteNote ? <Body muted small>{pasteNote}</Body> : null}
          {recipient.state === "ok" ? (
            <View testID="recipient-kind" style={{ gap: 10, padding: 12, borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg }}>
              <Badge tone={recipient.kind === "hybrid" ? "success" : "neutral"} icon={recipient.kind === "hybrid" ? "shield" : "lock"}>{KIND_LABEL[recipient.kind]}</Badge>
              <Body muted small>{recipient.kind === "hybrid" ? "Valid. Funds sent here are protected by two keys, one of them quantum-resistant." : "Valid. This is a classical address: it can receive payments, and its Ed25519 key is not quantum-resistant."}</Body>
              <AddressChunks address={recipient.address} />
              {own ? <Body muted small>This is one of your own addresses.</Body> : null}
            </View>
          ) : null}
          <Button label="Continue" iconEnd="right" disabled={recipient.state !== "ok"} onPress={() => { setToTouched(true); if (recipient.state === "ok") setStep("amount"); }} testID="send-continue" />
        </Card>
      ) : null}

      {step === "amount" && recipient.state === "ok" ? (
        <Card title="How much?">
          <View style={{ flexDirection: "row", alignItems: "center", gap: 10, padding: 12, borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg }}>
            <Text style={{ color: p["text-secondary"], fontSize: 15 }}>To</Text>
            <Text style={{ flex: 1, color: p.text, fontFamily: undefined, fontSize: 14 }} numberOfLines={1}>{`${recipient.address.slice(0, 12)}…${recipient.address.slice(-6)}`}</Text>
            <Pressable accessibilityRole="button" accessibilityLabel="Change recipient" onPress={() => setStep("recipient")} style={{ minHeight: 44, justifyContent: "center" }}>
              <Text style={{ color: p.text, textDecorationLine: "underline", fontSize: 15 }}>Change</Text>
            </Pressable>
          </View>
          {from === "classical" && !spender ? <Banner tone="warning" title="Finish the conversion first">The conversion of the classical address to a quantum-resistant key is half done. Finish it in Settings, under Advanced, before sending from it.</Banner> : null}
          {classicalFunds > 0 && hybridFunds === 0 && from === "hybrid" ? <Banner tone="warning" title="Your funds are on your classical address">Choose it under Advanced below, or move them to your hybrid address in Settings.</Banner> : null}
          <Field
            label="Amount"
            value={amountText}
            onChangeText={setAmountText}
            keyboardType="decimal-pad"
            suffix="SWNM"
            testID="send-amount"
            error={check.state === "invalid" ? "Enter an amount such as 12.5, with at most 8 decimals." : check.state === "too_much" ? (check.max === null ? "Your spendable balance does not cover the network fee." : `You can send at most ${money(check.max)} right now: the network fee is added to the amount.`) : undefined}
          />
          <View style={{ gap: 2 }}>
            <Text testID="available" style={{ color: p["text-secondary"], fontSize: 14 }}>{acct ? `Available: ${swnm(acct.spendable)}` : "Reading your balance…"}</Text>
            <Button kind="ghost" label="Send the maximum" disabled={max === null} onPress={() => max !== null && setAmountText(plainSwnm(max))} testID="send-max" />
          </View>
          <View testID="send-fee" style={{ gap: 6, padding: 12, borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
              <Text style={{ color: p.text, fontWeight: "600", fontSize: 15 }}>Network fee</Text>
              <Text style={{ color: p.text, fontSize: 15, fontVariant: ["tabular-nums"] }}>{money(fee ?? cost.fee)}</Text>
            </View>
            <Body muted small>{spender?.scheme === "ed25519" ? `A classical payment is about ${kilobytes(cost.bytes)}: ${Number(cost.fee / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte.` : `${Number((fee ?? cost.fee) / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte, set by the network and paid on top of the amount.`}</Body>
          </View>
          {spender?.scheme === "hybrid" ? <HybridNote chainId={chainId} boxed /> : null}
          {spender?.scheme === "ed25519" ? <Body muted small testID="classical-note">This payment is signed with the classical Ed25519 key alone: it is small (about {kilobytes(cost.bytes)}, fee about {swnm(cost.fee)}) but it is not quantum-resistant.</Body> : null}
          <Field label="Public note (optional)" value={memo} onChangeText={setMemo} hint="Public: anyone can read it on the chain." error={memoBytes.length > MEMO_MAX ? `At most ${MEMO_MAX} bytes.` : undefined} />
          <Details title="Advanced: send from the classical address" open={from === "classical"} testID="advanced-toggle">
            <Segmented<AccountKind>
              label="Send from"
              value={from}
              onChange={(v) => {
                setFrom(v);
                setTouched(true);
              }}
              options={[
                { value: "hybrid", label: `Hybrid${chain.hybrid ? ` · ${swnm(chain.hybrid.spendable)}` : ""}` },
                { value: "classical", label: `Classical${chain.classical ? ` · ${swnm(chain.classical.spendable)}` : ""}` },
              ]}
            />
            <AddressChunks address={fromAddress} />
          </Details>
          <View style={{ flexDirection: "row", gap: 12 }}>
            <Button grow kind="secondary" icon="left" label="Back" onPress={() => setStep("recipient")} />
            <Button grow label="Review" iconEnd="right" disabled={!draft} onPress={() => draft && setStep("review")} testID="send-review" />
          </View>
        </Card>
      ) : null}

      {step === "review" && draft && recipient.state === "ok" && fee !== null && total !== null && spender ? (
        <Card title="Review and send">
          <View style={{ gap: 4 }}>
            <Text style={{ color: p["text-secondary"], fontSize: 12, letterSpacing: 1.2, textTransform: "uppercase", fontWeight: "600" }}>You send</Text>
            <ExactAmount testID="review-amount" cygnets={draft.amount} />
          </View>
          <View style={{ gap: 10, padding: 12, borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
              <Text style={{ color: p.text, fontWeight: "600", fontSize: 16 }}>To</Text>
              <Badge tone={recipient.kind === "hybrid" ? "success" : "neutral"} icon={recipient.kind === "hybrid" ? "shield" : "lock"}>{KIND_LABEL[recipient.kind]}</Badge>
            </View>
            <AddressChunks address={recipient.address} check testID="review-to" />
            <Body muted small>Compare the first and the last group with the address you were given. They are outlined.</Body>
          </View>
          <View>
            <Fact label="From">{from === "hybrid" ? "Your hybrid address" : "Your classical address"}</Fact>
            <Fact label="Amount">{money(draft.amount)}</Fact>
            <Fact label="Network fee">
              <View style={{ gap: 2 }}>
                <Text style={{ color: p.text, fontSize: 16 }}>{money(fee)}</Text>
                <Text testID="review-fee" style={{ color: p["text-secondary"], fontSize: 14 }}>{Number(fee / BASE_FEE_PER_BYTE).toLocaleString("en-US")} bytes at 10 cygnets per byte</Text>
              </View>
            </Fact>
            <Fact label="Total taken from your balance" strong>{money(total)}</Fact>
            <Fact label="Signature" last={!memo}>{spender.scheme === "hybrid" ? "Hybrid: Ed25519 and ML-DSA-65" : "Ed25519 only (not quantum-resistant)"}</Fact>
            {memo ? <Fact label="Public note" last>{memo}</Fact> : null}
          </View>
          <Banner tone="warning" title="This cannot be undone">Once a block includes the payment it cannot be cancelled or reversed. Check the address, the amount and the fee before you send.</Banner>
          {offline ? <Banner tone="danger" title="No connection">{`${friendly(chain.error)} Sending is paused until the connection is back.`}</Banner> : null}
          {refused ? <Banner tone="danger">{NOT_CONFIRMED}</Banner> : null}
          <Button kind="critical" label={`Send ${money(draft.amount)}`} disabled={offline || (spendable !== null && total > spendable)} onPress={() => void send()} testID="confirm-send" />
          <Button kind="secondary" icon="left" label="Edit" onPress={() => setStep("amount")} />
        </Card>
      ) : null}
    </Rise>
  );
}

function SendResult({ ctx, result, onRetry, onEdit, onDone, onActivity }: { ctx: Ctx; result: Result; onRetry: () => void; onEdit: () => void; onDone: () => void; onActivity: (id: string) => void }) {
  const p = usePalette();
  const rows = useRows(ctx);
  const id = result.kind === "sent" ? result.id : null;
  const row = id ? (rows?.find((r) => r.id === id) ?? null) : null;
  const confirmed = row !== null && !row.pending;
  const state = result.kind === "failed" ? "failed" : result.kind === "sending" ? "sending" : confirmed ? "confirmed" : "pending";
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (state !== "pending") return;
    const t = setInterval(() => setNow(Date.now()), 5_000);
    return () => clearInterval(t);
  }, [state]);
  const slow = state === "pending" && result.kind === "sent" && now - result.at > SLOW_AFTER_MS;
  const { amount, fee, to: toAddress } = result.summary;
  const heading = { sending: "Sending your payment", pending: "Payment sent to the network", confirmed: "Payment confirmed", failed: "Payment not sent" }[state];
  return (
    <Rise>
      <H1>Send</H1>
      <Card tone={state === "failed" ? "danger" : undefined}>
        <StatusMark state={state} />
        <Text accessibilityRole="header" aria-level={2} style={{ color: p.text, fontSize: 24, fontWeight: "600", textAlign: "center", letterSpacing: -0.3 }}>{heading}</Text>
        <View testID="payment-state" accessibilityLiveRegion="polite" style={{ alignItems: "center" }}>
          {state === "sending" ? <StatusPill status="pending" label="Signing and sending" /> : null}
          {state === "pending" ? <StatusPill status={slow ? "stale" : "pending"} label={slow ? "Taking longer than usual" : "Pending"} /> : null}
          {state === "confirmed" ? <StatusPill status="verified" label={`Confirmed${row?.confirmations ? ` · ${row.confirmations} confirmation${row.confirmations === 1 ? "" : "s"}` : ""}`} /> : null}
          {state === "failed" ? <StatusPill status="rejected" label="Not sent" /> : null}
        </View>
        {state === "confirmed" && row?.height ? <BlockSeal ctx={ctx} height={row.height} caption={`Sealed in block ${row.height.toLocaleString("en-US")}`} /> : null}
        {state === "sending" ? <Body muted>{result.summary.scheme === "hybrid" ? "Signing with both keys and handing the payment to the network. Keep the app open." : "Signing with the classical key and handing the payment to the network. Keep the app open."}</Body> : null}
        {state === "pending" ? <Body muted>{`The network accepted your payment. It is confirmed when a block includes it: a block comes about every two minutes, sometimes sooner, sometimes much later. ${slow ? "It is taking longer than usual; you do not need to send it again. " : ""}Keep the app open: while the wallet is unlocked, it hands the payment to the network again if it is still waiting. This screen updates by itself.`}</Body> : null}
        {state === "confirmed" ? <Body muted>{`A block includes your payment${row?.height ? ` (block ${row.height.toLocaleString("en-US")})` : ""}. Every block added on top makes it safer; after about 30 confirmations (about an hour) it is very unlikely to change.`}</Body> : null}
        {state === "failed" && result.kind === "failed" ? (
          <>
            <Body muted>Nothing was sent and your balance did not change. Check your connection, then try again. If it keeps failing, restart the wallet and check the amount and the address.</Body>
            <Details title="Technical detail"><Mono size={13}>{result.reason}</Mono></Details>
          </>
        ) : null}
        {state !== "failed" ? (
          <View>
            <Fact label="Amount">{money(amount)}</Fact>
            <Fact label="Network fee">{money(fee)}</Fact>
            <Fact label="To" last={!id}><AddressChunks address={toAddress} /></Fact>
            {id ? <Fact label="Transaction ID" last><Mono testID="sent-id" size={13}>{id}</Mono></Fact> : null}
          </View>
        ) : null}
        {state === "failed" ? (
          <View style={{ flexDirection: "row", gap: 12 }}>
            <Button grow kind="secondary" label="Edit payment" onPress={onEdit} />
            <Button grow label="Try again" onPress={onRetry} />
          </View>
        ) : state === "sending" ? null : (
          <View style={{ gap: 12 }}>
            <Button label="Done" onPress={onDone} testID="send-done" />
            {id ? <Button kind="secondary" label="View in activity" onPress={() => onActivity(id)} /> : null}
          </View>
        )}
      </Card>
    </Rise>
  );
}
