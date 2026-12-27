// Advanced: the classical (v0) address of the same recovery phrase. Its balance is shown, it can be emptied into the hybrid address
// by an ordinary payment, and the older in-place conversion stays available below.
import { useCallback, useMemo, useState } from "react";

import { swnm } from "@swanomaly/ui";
import { CHAIN_ID, conversionFees, conversionPhase, hybridKeyPairFor, kilobytes, minimumFee, paymentCost, runConversion, signTransfer, spenderFor, sweepAmount, toHex, transactionId } from "@swanomaly/wallet";

import { api } from "./api.ts";
import { usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { money } from "./money.ts";
import { pendingNonce } from "./outbox.ts";
import { confirmWithBiometrics } from "./platform.ts";
import { NOT_CONFIRMED } from "./words.ts";
import { AddressChunks, Banner, Body, Button, Card } from "./ui.tsx";

export function AdvancedCard({ ctx }: { ctx: Ctx }) {
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const { accounts } = ctx;
  const load = useCallback(() => Promise.all([a.account(accounts.classical.address), a.history(accounts.classical.address)]), [a, accounts]);
  const { data } = usePoll(load, 5_000);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const chainId = CHAIN_ID[ctx.network];
  const acct = data?.[0] ?? null;
  const phase = acct && data ? conversionPhase(acct.multisig, data[1].filter((t) => t.sender === accounts.classical.address)) : null;
  const spender = phase ? spenderFor(accounts, "classical", phase) : null;
  const nonce = acct ? Math.max(acct.nonce, pendingNonce.get(accounts.classical.address) ?? 0) : null;
  const probe = { chainId, sender: accounts.classical.bytes, nonce: BigInt(nonce ?? 0), to: accounts.hybrid.bytes, amount: 0n, memo: new Uint8Array() };
  const fee = spender ? minimumFee(probe, spender.scheme) : null;
  const amount = acct && fee !== null ? sweepAmount(BigInt(acct.spendable), fee) : null;

  const move = async () => {
    if (!spender || fee === null || amount === null || nonce === null) return;
    if (!(await confirmWithBiometrics("Move the funds to your hybrid address"))) return setError(NOT_CONFIRMED);
    setBusy(true);
    setError(null);
    try {
      const tx = { ...probe, fee, amount };
      const r = await a.broadcast(toHex(signTransfer(tx, spender.signer)));
      if (r.id !== toHex(transactionId(tx))) throw new Error("the node returned another transaction id");
      pendingNonce.set(accounts.classical.address, nonce + 1);
      setDone(true);
      setAsking(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Advanced: classical address">
      <Body muted>Your recovery phrase also gives the classical address that wallets made before the hybrid default used. It is derived from the same phrase, so nothing else needs saving, and its funds are yours. Its Ed25519 key is not quantum-resistant.</Body>
      <AddressChunks address={accounts.classical.address} testID="classical-address-settings" />
      <Body testID="classical-balance-settings">{acct ? `Balance: ${money(acct.balance)}` : "Reading the balance…"}</Body>
      {acct && acct.balance > 0 && phase !== "created" ? (
        asking ? (
          <>
            <Body muted>{`One payment of ${amount === null ? "nothing" : swnm(amount)} to your hybrid address${fee === null ? "" : ` (network fee ${swnm(fee)}, taken from the classical balance)`}. A payment cannot be reversed once a block includes it.`}</Body>
            {amount === null ? <Banner tone="danger">The balance does not cover the network fee.</Banner> : null}
            <Button label={busy ? "Sending…" : "Move everything to the hybrid address"} disabled={busy || amount === null} onPress={() => void move()} testID="sweep" />
            <Button kind="secondary" label="Cancel" disabled={busy} onPress={() => setAsking(false)} />
          </>
        ) : (
          <Button kind="secondary" label="Move the funds to my hybrid address" onPress={() => setAsking(true)} testID="sweep-ask" />
        )
      ) : null}
      {done ? <Banner tone="success"><Body testID="moved">Sent. The funds reach your hybrid address once a block includes the payment.</Body></Banner> : null}
      {error ? <Banner tone="danger" title="Could not send">{error}</Banner> : null}
    </Card>
  );
}

/** Moves the account to a hybrid Ed25519 + ML-DSA-65 key in two transactions, without changing its address. */
export function QuantumCard({ ctx }: { ctx: Ctx }) {
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const classicalAddress = ctx.accounts.classical.address;
  const load = useCallback(() => Promise.all([a.account(classicalAddress), a.history(classicalAddress)]), [a, classicalAddress]);
  const { data } = usePoll(load, 5_000);
  const hybrid = useMemo(() => hybridKeyPairFor(ctx.key), [ctx.key]);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const chainId = CHAIN_ID[ctx.network];
  const fees = conversionFees(chainId, ctx.key, hybrid);
  const total = fees.create + fees.update;
  const payment = paymentCost("hybrid", chainId);
  if (!data) return null;
  const phase = conversionPhase(data[0].multisig, data[1].filter((t) => t.sender === classicalAddress));

  const convert = async () => {
    if (!(await confirmWithBiometrics("Convert the classical address to a quantum-resistant key"))) return setError(NOT_CONFIRMED);
    setBusy(true);
    setError(null);
    try {
      await runConversion({
        chainId,
        own: ctx.key,
        hybrid,
        io: {
          account: () => a.account(classicalAddress),
          history: async () => (await a.history(classicalAddress)).filter((t) => t.sender === classicalAddress),
          broadcast: a.broadcast,
          wait: (ms) => new Promise((r) => setTimeout(r, ms)),
          now: () => Date.now(),
        },
        pendingNonce: () => pendingNonce.get(classicalAddress) ?? 0,
        setPendingNonce: (n) => pendingNonce.set(classicalAddress, n),
        onStatus: setStatus,
      });
      setAsking(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (phase === "hybrid") {
    return (
      <Card title="Advanced: classical address, quantum protection">
        <Body muted>This classical address was converted in place to a hybrid key: an Ed25519 key and an ML-DSA-65 key (FIPS 204). A payment needs both signatures, so a future quantum computer that forges the Ed25519 half still cannot spend.</Body>
        <Body muted>The address did not change. Payments are larger (about {kilobytes(payment.bytes)}), so their network fee is about {swnm(payment.fee)}.</Body>
        {status ? <Body>{status}</Body> : null}
      </Card>
    );
  }
  return (
    <Card title="Advanced: classical address, quantum protection">
      <Body muted>
        {phase === "created"
          ? "The conversion is half done: the first transaction is in the chain, the second is not. Finish it to be able to send again."
          : "Today the classical address is protected by an Ed25519 key. A large quantum computer could one day forge it. Instead of moving the funds, you can add an ML-DSA-65 key (FIPS 204) to this same address so that a payment needs both signatures."}
      </Body>
      {asking || phase === "created" ? (
        <>
          <Body muted>Two transactions, about {swnm(total)} of network fees in total. Your address and your funds do not move. Each payment afterwards is about {kilobytes(payment.bytes)} and costs about {swnm(payment.fee)} of network fee. Keep the app open until it says Done; if you close it, come back here and finish. The recovery phrase gives both keys.</Body>
          <Button label={busy ? "Converting…" : phase === "created" ? "Finish the conversion" : "Convert the classical address"} disabled={busy} onPress={() => void convert()} testID="convert" />
          {phase === "created" || busy ? null : <Button kind="secondary" label="Cancel" onPress={() => setAsking(false)} />}
        </>
      ) : (
        <Button kind="secondary" label="Convert the classical address in place" onPress={() => setAsking(true)} testID="quantum" />
      )}
      {status ? <Body>{status}</Body> : null}
      {error ? <Banner tone="danger" title="Could not convert">{error}</Banner> : null}
    </Card>
  );
}

