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
import { Rise, Stamp, WaxChip } from "./motion.tsx";
import { PulseCard } from "./pulse.tsx";
import { pairingOffered } from "./rigs.ts";
import { tableTitle } from "./tables.ts";
import { DISPLAY, PALETTES, usePalette } from "./theme.ts";
import { Stage } from "./Stage.tsx";
import { Body, Button, Card, Eyebrow, HiddenH1, TextLink } from "./ui.tsx";
import { AccountSwitcher, LiveDot, SealImage, useArrivals } from "./wow.tsx";

const INK = PALETTES.ink;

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
  return (
    <Rise>
      <HiddenH1>Home</HiddenH1>
      <Stage
        kind="bell"
        top={214}
        stir={arrivals}
        above={
          <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
            <LiveDot live={!offline && chain.tip !== null} arrivals={arrivals} />
            <Text style={{ color: INK["text-secondary"], fontSize: 14, marginLeft: 8 }}>{offline ? "Offline" : chain.tip !== null ? `Live · block ${chain.tip.toLocaleString("en-US")}` : "Connecting"}</Text>
          </View>
        }
      >
        <View style={{ gap: 4 }}>
          <Eyebrow>{ctx.account === "hybrid" ? "Balance" : "Balance · classical account"}</Eyebrow>
          {balance === null && !offline && chain.updatedAt === null ? (
            <View accessibilityLabel="Reading your balance" style={{ gap: 8 }}>
              <Figure cygnets={null} size={64} testID="balance" />
              <Body muted small>Reading your balance…</Body>
            </View>
          ) : (
            <>
              <Figure cygnets={balance} size={64} testID="balance" countKey={ctx.account === "hybrid" ? ctx.accounts.hybrid.address : ctx.accounts.classical.address} />
              {balance === null ? <Body muted small>Your balance could not be read, so it is not shown. It is not zero: it is unknown.</Body> : null}
              {shown && shown.spendable !== shown.balance ? <Body muted small testID="spendable-line">Spendable now: {money(shown.spendable)}. {LOCKED_NOTE}</Body> : null}
            </>
          )}
        </View>
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow icon="send" label="Send" onPress={go.send} testID="home-send" />
          <Button grow kind="secondary" icon="receive" label="Receive" onPress={go.receive} testID="home-receive" />
        </View>
        <AccountSwitcher
          value={ctx.account}
          onChange={ctx.setAccount}
          addresses={{ hybrid: ctx.accounts.hybrid.address, classical: ctx.accounts.classical.address }}
          balances={{ hybrid: chain.hybrid ? chain.hybrid.balance : null, classical: chain.classical ? chain.classical.balance : null }}
        />
        {ctx.account === "classical" ? (
          chain.classical && chain.classical.balance > 0 ? <TextLink label="Move these funds to my hybrid address" onPress={go.settings} /> : null
        ) : classicalUsed(chain) && chain.classical && chain.classical.balance > 0 ? (
          <View style={{ borderWidth: 1, borderColor: INK.hairline, borderRadius: 14, padding: 16, gap: 2 }} accessible>
            <Text testID="classical-balance" style={{ color: INK["text-secondary"], fontSize: 15, lineHeight: 22 }}>
              Also on your classical address: <Text style={{ color: INK.text, fontWeight: "600" }}>{money(chain.classical.balance, { unit: false }).replace(/\.?0+$/, "")} SWNM</Text>.
            </Text>
            <TextLink label="Move it or keep using it" onPress={go.settings} />
          </View>
        ) : null}
      </Stage>
      {offline ? <OfflineBanner updatedAt={chain.updatedAt} known={balance !== null} onRetry={chain.refresh} /> : null}

      <PulseCard ctx={ctx} />

      <Card title="Recent activity">
        {rows === null ? (
          chain.error ? <ErrorBlock title="Activity could not be loaded" onRetry={chain.refresh}>{`${friendly(chain.error)} Your funds are not affected.`}</ErrorBlock> : <ActivitySkeleton />
        ) : rows.length === 0 ? (
          <EmptyBlock title="No activity yet" action={{ label: "Receive SWNM", onPress: go.receive }}>Payments you send and receive appear here. Share your address from Receive to get paid.</EmptyBlock>
        ) : (
          <>
            <View>{rows.slice(0, 4).map((r, i, all) => <ActivityRow key={r.id} row={r} onOpen={() => go.open(r.id)} last={i === all.length - 1} />)}</View>
            <TextLink label="See all activity" onPress={go.activity} />
          </>
        )}
      </Card>

      <Card title="Rigs">
        <WaxChip tone={online.length ? "live" : "neutral"} label={online.length ? "Online" : "No rig online"} />
        <Body muted>{ctx.rigs.length === 0 ? pairingOffered(ctx.network) ? "No rig paired yet. Each block also advances the small AI model of its table by one step." : "Pairing a mining computer is not available yet. Each block also advances the small AI model of its table by one step." : `${online.length} of ${ctx.rigs.length} online · ${hashrate(rate)}`}</Body>
      </Card>

      {block ? (
        <Card title="Latest block sealed">
          <View style={{ flexDirection: "row", alignItems: "center", gap: 20 }}>
            <Stamp id={block.hash} size={132}>
              <SealImage hash={block.hash} height={block.height} table={block.table_id} size={132} />
            </Stamp>
            <View style={{ flex: 1, gap: 4 }}>
              <Text style={{ color: p.text, fontFamily: DISPLAY, fontSize: 38, lineHeight: 44, letterSpacing: -1.2, fontWeight: "500", fontVariant: ["tabular-nums"] }} numberOfLines={1} adjustsFontSizeToFit>{block.height.toLocaleString("en-US")}</Text>
              <Body>{tableTitle(block.table_id)}</Body>
              <Body muted small>{ago(block.timestamp)}</Body>
            </View>
          </View>
          <Body muted small>Each seal is drawn from the block hash: the same block always gives the same seal.</Body>
        </Card>
      ) : null}
      <Body muted small>Your address {shortAddress(ctx.address)}</Body>
    </Rise>
  );
}
