// Home: the balance first (never an unknown balance shown as zero), the classical line when it matters, the two actions that
// matter, recent activity, then the rigs and the latest block.
import { useCallback, useMemo } from "react";
import { Text, View } from "react-native";
import { SvgXml } from "react-native-svg";

import { renderSvg, sealParams } from "@swanomaly/seal";
import { ago, hashrate } from "@swanomaly/ui";

import { ActivityRow, ActivitySkeleton, EmptyBlock, ErrorBlock, useRows } from "./Activity.tsx";
import { type Block, api } from "./api.ts";
import { Figure, OfflineBanner, shortAddress } from "./bits.tsx";
import { classicalUsed, friendly, useChain, usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { money } from "./money.ts";
import { Engraved, Rise, Stamp, WaxChip } from "./motion.tsx";
import { usePalette } from "./theme.ts";
import { Body, Button, Card, Eyebrow, H1, TextLink } from "./ui.tsx";

function SealOf({ block, size = 200 }: { block: Block; size?: number }) {
  const xml = useMemo(() => {
    try {
      return renderSvg(sealParams(block.hash, block.height, block.table_id), size);
    } catch {
      return null;
    }
  }, [block, size]);
  return xml ? <SvgXml xml={xml} width={size} height={size} accessibilityLabel={`Seal of block ${block.height}`} /> : null;
}

export function Home({ ctx, go }: { ctx: Ctx; go: { send: () => void; receive: () => void; activity: () => void; open: (id: string) => void; settings: () => void } }) {
  const p = usePalette();
  const chain = useChain();
  const rows = useRows(ctx);
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const latest = useCallback(() => a.blocks(1), [a]);
  const { data: blocks } = usePoll(latest, 5_000);
  const block = blocks?.[0] ?? null;
  const balance = chain.hybrid ? chain.hybrid.balance : null;
  const online = ctx.rigs.filter((r) => r.state === "online");
  const rate = online.reduce((n, r) => n + (r.stats?.attempts_per_second ?? 0), 0);
  const offline = chain.error !== null;
  return (
    <Rise>
      <H1>Home</H1>
      {offline ? <OfflineBanner updatedAt={chain.updatedAt} known={balance !== null} onRetry={chain.refresh} /> : null}
      <Card>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Eyebrow>Balance</Eyebrow>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
            <View style={{ width: 8, height: 8, borderRadius: 4, borderWidth: offline ? 1 : 0, borderColor: p["text-secondary"], backgroundColor: offline ? "transparent" : p.live }} />
            <Text style={{ color: p["text-secondary"], fontSize: 13 }}>{offline ? "Offline" : chain.tip !== null ? `Live · block ${chain.tip.toLocaleString("en-US")}` : "Connecting"}</Text>
          </View>
        </View>
        {balance === null && !offline && chain.updatedAt === null ? (
          <View accessibilityLabel="Reading your balance" style={{ gap: 8 }}>
            <Figure cygnets={null} testID="balance" />
            <Body muted small>Reading your balance…</Body>
          </View>
        ) : (
          <>
            <Figure cygnets={balance} testID="balance" countKey={ctx.address} />
            {balance === null ? <Body muted small>Your balance could not be read, so it is not shown. It is not zero: it is unknown.</Body> : null}
          </>
        )}
        {classicalUsed(chain) && chain.classical ? (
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
      </Card>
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
        <Body muted>{ctx.rigs.length === 0 ? "No rig paired yet." : `${online.length} of ${ctx.rigs.length} online · ${hashrate(rate)}`}</Body>
      </Card>
      {block ? (
        <Card>
          <Engraved wide>Block sealed</Engraved>
          <Text style={{ color: p.text, fontSize: 32, fontWeight: "600" }}>{block.height.toLocaleString("en-US")}</Text>
          <View style={{ alignItems: "center" }}>
            <Stamp id={block.hash} size={200}>
              <SealOf block={block} size={200} />
            </Stamp>
          </View>
          <Body muted>Table {block.table_id} · {ago(block.timestamp)}</Body>
        </Card>
      ) : null}
      <Body muted small>Your address {shortAddress(ctx.address)}</Body>
    </Rise>
  );
}
