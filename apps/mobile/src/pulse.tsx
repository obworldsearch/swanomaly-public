// The network pulse card of Home: the height of the chain, the time between blocks and the distinct addresses the chain has shown,
// read from the public API (`/v1/network`, `/v1/network/history`). Every sentence comes from `pulseModel` (@swanomaly/ui, tested):
// a figure the API did not give is not shown, an unfinished first scan says so, and the address count says what it counts.
import { useCallback, useMemo } from "react";
import { Text, View } from "react-native";

import { type PulseHistory, type PulseNetwork, pulseModel } from "@swanomaly/ui";

import { api } from "./api.ts";
import { useChain, usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { usePalette } from "./theme.ts";
import { Body, Card, Skeleton } from "./ui.tsx";
import { LiveDot, Sparkline, Stat, useArrivals } from "./wow.tsx";

/** Reads the two network documents; either may be missing (an older API has no history) and the card works with what it got. */
export function usePulse(ctx: Ctx) {
  const chain = useChain();
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const load = useCallback(async () => {
    const [n, h] = await Promise.allSettled([a.network(), a.networkHistory(48)]);
    if (n.status === "rejected" && h.status === "rejected") throw n.reason;
    return { network: n.status === "fulfilled" ? (n.value as PulseNetwork) : null, history: h.status === "fulfilled" ? (h.value as PulseHistory) : null };
  }, [a]);
  const { data, error } = usePoll(load, 20_000);
  const model = useMemo(() => pulseModel({ height: chain.tip, network: data?.network ?? null, history: data?.history ?? null }, error !== null && data === null), [chain.tip, data, error]);
  return { model, loaded: data !== null || error !== null };
}

export function PulseCard({ ctx }: { ctx: Ctx }) {
  const p = usePalette();
  const chain = useChain();
  const { model, loaded } = usePulse(ctx);
  const arrivals = useArrivals(model.height);
  const waiting = !loaded && model.state === "waiting";
  return (
    <Card title="Network pulse">
      <View accessibilityLiveRegion="polite" style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
        <LiveDot live={chain.error === null && model.height !== null} arrivals={arrivals} />
        <Text style={{ color: p["text-secondary"], fontSize: 13, flex: 1, marginLeft: 8 }}>{chain.error !== null ? "Offline: figures below are the last ones read" : model.height === null ? "Reading the chain" : arrivals > 0 ? "A new block just arrived" : "Following the chain"}</Text>
      </View>
      {waiting ? (
        <View style={{ gap: 10 }}>
          <Skeleton width="40%" height={28} />
          <Skeleton height={56} />
          <Skeleton width="70%" />
        </View>
      ) : (
        <>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 16 }}>
            <Stat label="Block height" value={model.heightText} testID="pulse-height" note={model.blockTime ? model.blockTime.text : null} />
            <Stat label="Addresses seen" value={model.addresses ? model.addresses.text : "Not read"} testID="pulse-addresses" note={model.addresses ? (model.newRecently ? model.newRecently.text : null) : "The server did not give the address count."} />
          </View>
          {model.series ? <Sparkline values={model.series} label={`Distinct addresses seen over time, from ${model.series[0]?.toLocaleString("en-US")} to ${model.series[model.series.length - 1]?.toLocaleString("en-US")}`} /> : null}
          {model.addresses ? <Body muted small>{model.addresses.note}</Body> : null}
          {model.addresses?.partialText ? <Body small testID="pulse-partial">{model.addresses.partialText} The count grows as the server finishes its first scan.</Body> : null}
        </>
      )}
    </Card>
  );
}
