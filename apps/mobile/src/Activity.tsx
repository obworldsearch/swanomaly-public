// Activity: every payment of the wallet's two addresses, pending ones first, and the detail of one payment.
import { useCallback, useMemo, useState } from "react";
import { Linking, Pressable, Text, View } from "react-native";

import { memoText, utc } from "@swanomaly/ui";
import { type Direction, SLOW_AFTER_MS, confirmationsOf, describeTx, stillPending } from "@swanomaly/wallet";

import { type Block, api } from "./api.ts";
import { friendly, useChain, useOutbox, usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { CopyButton, Mono, shortAddress } from "./bits.tsx";
import { money, moneyShort } from "./money.ts";
import { Rise } from "./motion.tsx";
import { StatusMark, StatusPill } from "./status.tsx";
import { DISPLAY, usePalette } from "./theme.ts";
import { BlockSeal } from "./wow.tsx";
import { AddressChunks, Banner, Body, Button, Card, Fact, H1, Icon, type IconName, Segmented, Skeleton } from "./ui.tsx";

/** One line of the activity list: a payment on the chain or one that is pending. */
export interface Row {
  id: string;
  direction: Direction;
  title: string;
  counterparty: string | null;
  amount: number | null;
  /** Signed from the wallet's point of view; 0 for a move between its own addresses. */
  delta: number | null;
  fee: number;
  sender: string;
  recipient: string | null;
  memo: string | null;
  height: number | null;
  confirmations: number | null;
  pending: boolean;
  /** Milliseconds since the payment was sent from this app (pending only). */
  sentAt: number | null;
}

/** The wallet's rows: pending payments first, then the chain, newest first. `null` while the history is being read. */
export function useRows(ctx: Ctx): Row[] | null {
  const chain = useChain();
  const sent = useOutbox();
  return useMemo(() => {
    if (chain.txs === null) return null;
    const own = new Set([ctx.accounts.hybrid.address, ctx.accounts.classical.address]);
    const pending: Row[] = stillPending(sent, chain.txs).map((e) => {
      const moved = own.has(e.to);
      return { id: e.id, direction: moved ? "moved" : "sent", title: moved ? "Moved between your addresses" : "Sent", counterparty: e.to, amount: e.amount, delta: moved ? 0 : -e.amount, fee: e.fee, sender: e.from, recipient: e.to, memo: null, height: null, confirmations: null, pending: true, sentAt: e.at };
    });
    const confirmed: Row[] = chain.txs.map((t) => {
      const v = describeTx(t, own);
      return { id: t.id, direction: v.direction, title: v.title, counterparty: v.counterparty, amount: t.amount, delta: v.delta, fee: t.fee, sender: t.sender, recipient: t.recipient, memo: memoText(t.memo), height: t.height, confirmations: confirmationsOf(chain.tip, t.height), pending: false, sentAt: null };
    });
    return [...pending, ...confirmed];
  }, [chain.txs, chain.tip, sent, ctx.accounts]);
}

const DIR_ICON: Record<Direction, IconName> = { sent: "up", received: "down", moved: "refresh", other: "explore" };

function amountText(row: Row): string {
  if (row.amount === null) return "—";
  if (row.direction === "moved" || row.direction === "other") return moneyShort(row.amount);
  return moneyShort(row.delta ?? 0, { signed: true });
}

export function ActivityRow({ row, onOpen, last }: { row: Row; onOpen: () => void; last?: boolean }) {
  const p = usePalette();
  const who = row.counterparty ? `${row.direction === "received" ? "from" : "to"} ${shortAddress(row.counterparty)}` : "";
  const color = row.direction === "received" ? p["proof-verified"] : p.text;
  const status = row.pending ? "Pending" : row.confirmations === null ? `Block ${row.height?.toLocaleString("en-US")}` : `${row.confirmations.toLocaleString("en-US")} confirmation${row.confirmations === 1 ? "" : "s"}`;
  return (
    <Pressable testID="activity-row" accessibilityRole="button" onPress={onOpen} style={({ pressed }) => ({ flexDirection: "row", alignItems: "center", gap: 12, minHeight: 72, paddingVertical: 14, borderBottomWidth: last ? 0 : 1, borderBottomColor: p.hairline, opacity: pressed ? 0.7 : 1 })}>
      <View style={{ width: 40, height: 40, borderRadius: 20, borderWidth: 1, borderColor: row.direction === "received" ? p["proof-verified"] : p.hairline, backgroundColor: p.bg, alignItems: "center", justifyContent: "center" }}>
        <Icon name={DIR_ICON[row.direction]} size={20} color={row.direction === "received" ? p["proof-verified"] : p.text} />
      </View>
      <View style={{ flex: 1, gap: 2 }}>
        <Text style={{ color: p.text, fontWeight: "600", fontSize: 16 }} numberOfLines={1}>{row.title}</Text>
        {who ? <Text style={{ color: p["text-secondary"], fontSize: 13 }} numberOfLines={1}>{who}</Text> : null}
      </View>
      <View style={{ alignItems: "flex-end", gap: 2, maxWidth: "48%" }}>
        <Text style={{ color, fontSize: 15, fontWeight: "600", fontVariant: ["tabular-nums"] }} numberOfLines={1} adjustsFontSizeToFit>{amountText(row)}</Text>
        <Text style={{ color: row.pending ? p["proof-pending"] : p["text-secondary"], fontSize: 13 }}>{status}</Text>
      </View>
    </Pressable>
  );
}

export function ActivitySkeleton() {
  return (
    <View accessibilityLabel="Loading activity" style={{ gap: 14 }}>
      {[0, 1, 2].map((i) => (
        <View key={i} style={{ flexDirection: "row", gap: 12, alignItems: "center" }}>
          <Skeleton width={40} height={40} />
          <View style={{ flex: 1, gap: 8 }}>
            <Skeleton width="45%" />
            <Skeleton width="30%" height={12} />
          </View>
          <Skeleton width={90} />
        </View>
      ))}
    </View>
  );
}

export function EmptyBlock({ title, children, action }: { title: string; children: string; action?: { label: string; onPress: () => void } }) {
  const p = usePalette();
  return (
    <View style={{ alignItems: "center", gap: 12, paddingHorizontal: 20, paddingVertical: 28 }}>
      <View style={{ width: 48, height: 48, borderRadius: 24, borderWidth: 1, borderColor: p.hairline, alignItems: "center", justifyContent: "center" }}>
        <Icon name="inbox" size={22} color={p["text-secondary"]} />
      </View>
      <Text style={{ color: p.text, fontWeight: "600", fontSize: 17, textAlign: "center" }} accessibilityRole="header">{title}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: 15, lineHeight: 22, textAlign: "center" }}>{children}</Text>
      {action ? <Button kind="secondary" label={action.label} onPress={action.onPress} /> : null}
    </View>
  );
}

export function ErrorBlock({ title, children, onRetry }: { title: string; children: string; onRetry: () => void }) {
  const p = usePalette();
  return (
    <View style={{ alignItems: "center", gap: 12, paddingHorizontal: 20, paddingVertical: 28 }}>
      <View style={{ width: 48, height: 48, borderRadius: 24, borderWidth: 1, borderColor: p.danger, alignItems: "center", justifyContent: "center" }}>
        <Icon name="alert" size={22} color={p.danger} />
      </View>
      <Text style={{ color: p.text, fontWeight: "600", fontSize: 17, textAlign: "center" }} accessibilityRole="header">{title}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: 15, lineHeight: 22, textAlign: "center" }}>{children}</Text>
      <Button kind="secondary" label="Try again" onPress={onRetry} />
    </View>
  );
}

type Filter = "all" | "received" | "sent";

export function Activity({ ctx, onOpen, onReceive }: { ctx: Ctx; onOpen: (id: string) => void; onReceive: () => void }) {
  const chain = useChain();
  const rows = useRows(ctx);
  const [filter, setFilter] = useState<Filter>("all");
  const shown = rows?.filter((r) => filter === "all" || (filter === "received" ? r.direction === "received" : r.direction === "sent" || r.direction === "moved")) ?? null;
  return (
    <Rise>
      <H1 scene="chain" lead="Every payment of your two addresses, newest first.">Activity</H1>
      {rows !== null && rows.length > 0 ? <Segmented<Filter> label="Show" value={filter} onChange={setFilter} options={[{ value: "all", label: "All" }, { value: "received", label: "Received" }, { value: "sent", label: "Sent" }]} /> : null}
      <Card>
        {rows === null ? (
          chain.error ? <ErrorBlock title="Activity could not be loaded" onRetry={chain.refresh}>{`${friendly(chain.error)} Check your connection and try again. Your funds are not affected.`}</ErrorBlock> : <ActivitySkeleton />
        ) : rows.length === 0 ? (
          <EmptyBlock title="No activity yet" action={{ label: "Receive SWNM", onPress: onReceive }}>Payments you send and receive appear here. Share your address from Receive to get paid.</EmptyBlock>
        ) : shown && shown.length === 0 ? (
          <EmptyBlock title="Nothing matches this filter">Try another filter to see the rest of your activity.</EmptyBlock>
        ) : (
          <View>{shown?.map((r, i) => <ActivityRow key={r.id} row={r} onOpen={() => onOpen(r.id)} last={i === shown.length - 1} />)}</View>
        )}
      </Card>
    </Rise>
  );
}

export function ActivityDetail({ ctx, id, onBack, explorer }: { ctx: Ctx; id: string; onBack: () => void; explorer: string | null }) {
  const rows = useRows(ctx);
  const row = rows?.find((r) => r.id === id) ?? null;
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const height = row?.height ?? null;
  const load = useCallback((): Promise<Block | null> => (height === null ? Promise.resolve(null) : a.block(String(height)).then((b) => b.block)), [a, height]);
  const { data: block } = usePoll(load, 60_000);
  const [now] = useState(() => Date.now());
  if (rows === null) return <Rise><H1 scene="pay">Payment</H1><Card><ActivitySkeleton /></Card></Rise>;
  if (!row)
    return (
      <Rise>
        <H1 scene="pay">Payment</H1>
        <Card><ErrorBlock title="This payment is not in your activity" onRetry={onBack}>It may belong to another wallet, or it is too old to be listed here. Go back to your activity.</ErrorBlock></Card>
      </Rise>
    );
  const own = new Set([ctx.accounts.hybrid.address, ctx.accounts.classical.address]);
  const slow = row.pending && row.sentAt !== null && now - row.sentAt > SLOW_AFTER_MS;
  const state = row.pending ? "pending" : "confirmed";
  const heading = row.direction === "received" ? "Payment received" : row.direction === "moved" ? "Moved between your addresses" : row.direction === "sent" ? "Payment sent" : row.title;
  return (
    <Rise>
      <H1 scene="pay" back={{ label: "Activity", onPress: onBack }}>{heading}</H1>
      <Card>
        <StatusMark state={state} size={72} />
        <View style={{ alignSelf: "center" }}>
          <StatusPill status={row.pending ? (slow ? "stale" : "pending") : "verified"} label={row.pending ? (slow ? "Taking longer than usual" : "Pending") : `Confirmed${row.confirmations ? ` · ${row.confirmations.toLocaleString("en-US")} confirmation${row.confirmations === 1 ? "" : "s"}` : ""}`} testID="detail-status" />
        </View>
        {!row.pending && height !== null ? <BlockSeal ctx={ctx} height={height} size={140} caption={`Sealed in block ${height.toLocaleString("en-US")}`} /> : null}
        {row.pending ? <Body muted>{slow ? "The network accepted this payment and it is taking longer than usual to be included. You do not need to send it again. " : "The network accepted this payment. It is confirmed when a block includes it: a block comes about every two minutes. "}This screen updates by itself.</Body> : null}
        <View>
          <Fact label={row.direction === "received" ? "You received" : "Amount"}><AmountLine row={row} /></Fact>
          <Fact label="Network fee">{row.direction === "received" ? "Paid by the sender" : money(row.fee)}</Fact>
          {row.memo ? <Fact label="Public note">{row.memo}</Fact> : null}
          {height !== null ? <Fact label="Block">{`${height.toLocaleString("en-US")}${block ? ` · ${utc(block.timestamp)}` : ""}`}</Fact> : null}
          <Fact label={row.direction === "received" ? "Received on" : "Sent from"} last><View style={{ gap: 6 }}><AddressChunks address={row.direction === "received" ? (row.recipient ?? "") : row.sender} /><Body muted small>{(row.direction === "received" ? row.recipient : row.sender) === ctx.accounts.hybrid.address ? "Your hybrid address" : "Your classical address"}</Body></View></Fact>
        </View>
        {row.counterparty && !own.has(row.counterparty) ? (
          <View style={{ gap: 8 }}>
            <Body strong>{row.direction === "received" ? "From" : "To"}</Body>
            <AddressChunks address={row.counterparty} />
          </View>
        ) : null}
        <View style={{ gap: 8 }}>
          <Body strong>Transaction ID</Body>
          <Mono testID="tx-id">{row.id}</Mono>
          <CopyButton text={row.id} label="Copy transaction ID" />
          {explorer ? <Button kind="secondary" icon="external" label="Open in the explorer" onPress={() => void Linking.openURL(`${explorer.replace(/\/$/, "")}/tx/${row.id}`)} /> : null}
        </View>
      </Card>
    </Rise>
  );
}

function AmountLine({ row }: { row: Row }) {
  const p = usePalette();
  const full = row.amount === null ? "—" : row.direction === "moved" || row.direction === "other" ? money(row.amount) : money(row.delta ?? 0, { signed: true });
  return <Text style={{ color: row.direction === "received" ? p["proof-verified"] : p.text, fontFamily: DISPLAY, fontSize: 24, lineHeight: 30, letterSpacing: -0.5, fontWeight: "500", fontVariant: ["tabular-nums"] }}>{full}</Text>;
}
