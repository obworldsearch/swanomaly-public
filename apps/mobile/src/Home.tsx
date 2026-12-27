// Home: the balance first (never an unknown balance shown as zero) with the two accounts of the phrase side by side, the two actions
// that matter, the pulse of the network, recent activity, the rigs and the latest block.
import { useCallback, useMemo } from "react";
import { Text, View } from "react-native";

import { ago, hashrate } from "@swanomaly/ui";
import { LOCKED_NOTE } from "@swanomaly/wallet";

import { ActivityRow, ActivitySkeleton, EmptyBlock, ErrorBlock, useRows } from "./Activity.tsx";
import { type Block, api } from "./api.ts";
import { Figure, OfflineBanner, shortAddress } from "./bits.tsx";
import { classicalUsed, friendly, useChain, usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { money } from "./money.ts";
import { Engraved, Rise, Stamp, WaxChip } from "./motion.tsx";
import { PulseCard } from "./pulse.tsx";
import { pairingOffered } from "./rigs.ts";
import { tableName } from "./tables.ts";
import { usePalette } from "./theme.ts";
import { Body, Button, Card, Eyebrow, HiddenH1, TextLink } from "./ui.tsx";
import { AccountSwitcher, Hero, LiveDot, SealImage, useArrivals } from "./wow.tsx";

export function Home({ ctx, go }: { ctx: Ctx; go: { send: () => void; receive: () => void; activity: () => void; open: (id: string) => void; settings: () => void } }) {
  const p = usePalette();
  const chain = useChain();
  const rows = useRows(ctx);
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const latest = useCallback(() => a.blocks(1), [a]);
  const { data: blocks } = usePoll(latest, 5_000);
  const block: Block | null = blocks?.[0] ?? null;
  const arrivals = useArrivals(chain.tip);
  const shown = ctx.account === "hybrid" ? chain.hybrid : chain.classical;
  const balance = shown ? shown.balance : null;
  const online = ctx.rigs.filter((r) => r.state === "online");
  const rate = online.reduce((n, r) => n + (r.stats?.attempts_per_second ?? 0), 0);
  const offline = chain.error !== null;
  const live = !offline && balance !== null;
  return (
    <Rise>
      <HiddenH1>Home</HiddenH1>
      {offline ? <OfflineBanner updatedAt={chain.updatedAt} known={balance !== null} onRetry={chain.refresh} /> : null}
      <Hero live={live}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Eyebrow>{ctx.account === "hybrid" ? "Balance" : "Balance · classical account"}</Eyebrow>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
            <LiveDot live={!offline && chain.tip !== null} arrivals={arrivals} />
            <Text style={{ color: p["text-secondary"], fontSize: 13, marginLeft: 8 }}>{offline ? "Offline" : chain.tip !== null ? `Live · block ${chain.tip.toLocaleString("en-US")}` : "Connecting"}</Text>
          </View>
        </View>
        {balance === null && !offline && chain.updatedAt === null ? (
          <View accessibilityLabel="Reading your balance" style={{ gap: 8 }}>
            <Figure cygnets={null} size={52} testID="balance" />
            <Body muted small>Reading your balance…</Body>
          </View>
        ) : (
          <>
            <Figure cygnets={balance} size={52} testID="balance" countKey={ctx.account === "hybrid" ? ctx.accounts.hybrid.address : ctx.accounts.classical.address} />
            {balance === null ? <Body muted small>Your balance could not be read, so it is not shown. It is not zero: it is unknown.</Body> : null}
            {shown && shown.spendable !== shown.balance ? <Body muted small testID="spendable-line">Spendable now: {money(shown.spendable)}. {LOCKED_NOTE}</Body> : null}
          </>
        )}
        <AccountSwitcher
          value={ctx.account}
          onChange={ctx.setAccount}
          addresses={{ hybrid: ctx.accounts.hybrid.address, classical: ctx.accounts.classical.address }}
          balances={{ hybrid: chain.hybrid ? chain.hybrid.balance : null, classical: chain.classical ? chain.classical.balance : null }}
        />
        {ctx.account === "classical" ? (
          chain.classical && chain.classical.balance > 0 ? <TextLink label="Move these funds to my hybrid address" onPress={go.settings} /> : null
        ) : classicalUsed(chain) && chain.classical && chain.classical.balance > 0 ? (
          <View style={{ borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg, padding: 12, gap: 2 }} accessible>
            <Text testID="classical-balance" style={{ color: p["text-secondary"], fontSize: 15, lineHeight: 22 }}>
              Also on your classical address: <Text style={{ color: p.text, fontWeight: "600" }}>{money(chain.classical.balance, { unit: false }).replace(/\.?0+$/, "")} SWNM</Text>.
            </Text>
            <TextLink label="Move it or keep using it" onPress={go.settings} />
          </View>
        ) : null}
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow icon="send" label="Send" onPress={go.send} testID="home-send" />
          <Button grow kind="secondary" icon="receive" label="Receive" onPress={go.receive} testID="home-receive" />
        </View>
      </Hero>

      <PulseCard ctx={ctx} />

      <Card title="Recent activity">
        {rows === null ? (
          chain.error ? <ErrorBlock title="Activity could not be loaded" onRetry={chain.refresh}>{`${friendly(chain.error)} Your funds are not affected.`}</ErrorBlock> : <ActivitySkeleton />
        ) : rows.length === 0 ? (
          <EmptyBlock title="No activity yet" action={{ label: "Receive SWNM", onPress: go.receive }}>Payments you send and receive appear here. Share your address from Receive to get paid.</EmptyBlock>
        ) : (
          <>
            {rows.slice(0, 4).map((r, i, all) => <ActivityRow key={r.id} row={r} onOpen={() => go.open(r.id)} last={i === all.length - 1} />)}
            <TextLink label="See all activity" onPress={go.activity} />
          </>
        )}
      </Card>

      <Card title="Rigs">
        <WaxChip tone={online.length ? "live" : "neutral"} label={online.length ? "Online" : "No rig online"} />
        <Body muted>{ctx.rigs.length === 0 ? pairingOffered(ctx.network) ? "No rig paired yet. Each block also advances the small AI model of its table by one step." : "Pairing a mining computer is not available yet. Each block also advances the small AI model of its table by one step." : `${online.length} of ${ctx.rigs.length} online · ${hashrate(rate)}`}</Body>
      </Card>

      {block ? (
        <Card>
          <Engraved wide>Latest block sealed</Engraved>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 16 }}>
            <Stamp id={block.hash} size={120}>
              <SealImage hash={block.hash} height={block.height} table={block.table_id} size={120} />
            </Stamp>
            <View style={{ flex: 1, gap: 4 }}>
              <Text style={{ color: p.text, fontSize: 30, fontWeight: "600", fontVariant: ["tabular-nums"] }} numberOfLines={1} adjustsFontSizeToFit>{block.height.toLocaleString("en-US")}</Text>
              <Body muted>{tableName(block.table_id)} · {ago(block.timestamp)}</Body>
              <Body muted small>Each seal is drawn from the block hash: the same block always gives the same seal.</Body>
            </View>
          </View>
        </Card>
      ) : null}
      <Body muted small>Your address {shortAddress(ctx.address)}</Body>
    </Rise>
  );
}
