// The look of the mobile wallet beyond the plain building blocks of ui.tsx (the scenes are in Stage.tsx): the block pulse, the account switcher, the sparkline and the seal of the block that holds a payment. Colours, radii and spacing come
// from the token themes; every moving part has a still version for reduced motion that carries the same information.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Animated, Easing, Pressable, Text, View } from "react-native";
import { Circle, Defs, LinearGradient, Path, Stop, Svg, SvgXml } from "react-native-svg";

import { renderSvg, sealParams } from "@swanomaly/seal";
import { sparkPath } from "@swanomaly/ui";
import type { AccountKind } from "@swanomaly/wallet";

import { api } from "./api.ts";
import { usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { moneyShort } from "./money.ts";
import { Stamp, useReducedMotion } from "./motion.tsx";
import { DISPLAY, MONO, PALETTES, RADIUS, SPACE, usePalette } from "./theme.ts";
import { Icon } from "./ui.tsx";

/* ---------- live ---------- */

/** Counts changes of `value` after the first reading: a new block arriving. */
export function useArrivals(value: number | null): number {
  const last = useRef<number | null>(null);
  const [n, setN] = useState(0);
  useEffect(() => {
    if (value === null) return;
    if (last.current !== null && value > last.current) setN((x) => x + 1);
    last.current = value;
  }, [value]);
  return n;
}

/** The live dot: steady when the network answers, a hollow ring when it does not; a ring spreads from it when a new block arrives. */
export function LiveDot({ live, arrivals = 0, size = 8 }: { live: boolean; arrivals?: number; size?: number }) {
  const p = usePalette();
  const reduce = useReducedMotion();
  const ring = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    if (reduce || arrivals === 0) return;
    ring.setValue(0);
    Animated.timing(ring, { toValue: 1, duration: 1200, easing: Easing.out(Easing.quad), useNativeDriver: true }).start();
  }, [arrivals, reduce, ring]);
  const box = size * 3;
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={{ width: box, height: box, alignItems: "center", justifyContent: "center", margin: -size }}>
      {live && !reduce ? <Animated.View style={{ position: "absolute", width: size, height: size, borderRadius: size, borderWidth: 2, borderColor: p.live, opacity: ring.interpolate({ inputRange: [0, 1], outputRange: [0.8, 0] }), transform: [{ scale: ring.interpolate({ inputRange: [0, 1], outputRange: [1, 3] }) }] }} /> : null}
      <View style={{ width: size, height: size, borderRadius: size / 2, borderWidth: live ? 0 : 1, borderColor: p["text-secondary"], backgroundColor: live ? p.live : "transparent" }} />
    </View>
  );
}

/** A small line chart of a series, with the last value marked; nothing is drawn under two values. */
export function Sparkline({ values, width = 280, height = 56, label }: { values: readonly number[] | null; width?: number; height?: number; label: string }) {
  const p = usePalette();
  const path = useMemo(() => sparkPath(values, width, height, 3), [values, width, height]);
  if (!path || !values) return null;
  const end = path.line.split(" ").slice(-2).map(Number);
  return (
    <Svg width="100%" height={height} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" accessibilityLabel={label} role="img">
      <Defs>
        <LinearGradient id="sparkFill" x1="0" y1="0" x2="0" y2="1">
          <Stop offset="0" stopColor={p.live} stopOpacity={0.3} />
          <Stop offset="1" stopColor={p.live} stopOpacity={0} />
        </LinearGradient>
      </Defs>
      <Path d={path.area} fill="url(#sparkFill)" />
      <Path d={path.line} stroke={p === PALETTES.ink ? p.live : p["proof-verified"]} strokeWidth={2} fill="none" strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
      {end.length === 2 && end.every(Number.isFinite) ? <Circle cx={end[0]} cy={end[1]} r={3.2} fill={p.text} /> : null}
    </Svg>
  );
}

/* ---------- accounts ---------- */

const KIND_LABEL: Record<AccountKind, string> = { hybrid: "Hybrid", classical: "Classical" };
const KIND_ROLE: Record<AccountKind, string> = { hybrid: "Primary", classical: "Advanced" };
const CAPTION: Record<AccountKind, string> = {
  hybrid: "Primary account: protected by two keys, one of them quantum-resistant.",
  classical: "Advanced account: one Ed25519 key, not quantum-resistant. Kept visible for funds sent to it.",
};

/** The two accounts of the recovery phrase, side by side: the hybrid one (primary) and the classical one, both always visible. */
export function AccountSwitcher({ value, onChange, addresses, balances }: { value: AccountKind; onChange: (k: AccountKind) => void; addresses: Record<AccountKind, string>; balances: Record<AccountKind, number | null> }) {
  const p = usePalette();
  return (
    <View style={{ gap: SPACE[12] }}>
    <View accessibilityRole="radiogroup" accessibilityLabel="Account" style={{ flexDirection: "row", gap: SPACE[8] }}>
      {(["hybrid", "classical"] as const).map((k) => {
        const on = k === value;
        const a = addresses[k];
        const b = balances[k];
        return (
          <Pressable
            key={k}
            testID={`account-${k}`}
            accessibilityRole="radio"
            accessibilityLabel={`${KIND_LABEL[k]} account, ${KIND_ROLE[k].toLowerCase()}, ${a}${b === null ? ", balance not read" : `, balance ${moneyShort(b)}`}`}
            accessibilityState={{ checked: on }}
            aria-checked={on}
            onPress={() => onChange(k)}
            style={({ pressed }) => ({ flex: 1, minWidth: 0, minHeight: 64, borderRadius: RADIUS.md, borderWidth: on ? 2 : 1, borderColor: on ? p.text : p["control-border"], backgroundColor: on ? p.selected : "transparent", paddingHorizontal: on ? 13 : 14, paddingVertical: on ? 11 : 12, gap: 4, opacity: pressed ? 0.8 : 1 })}
          >
            <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
              <Icon name={k === "hybrid" ? "shield" : "lock"} size={14} color={k === "hybrid" ? p["proof-verified"] : p["text-secondary"]} />
              <Text style={{ color: p.text, fontWeight: "600", fontSize: 15 }}>{KIND_LABEL[k]}</Text>
            </View>
            <Text numberOfLines={1} style={{ color: p["text-secondary"], fontFamily: MONO, fontSize: 12 }}>{a.length <= 16 ? a : `${a.slice(0, 9)}…${a.slice(-4)}`}</Text>
            <Text numberOfLines={1} style={{ color: p.text, fontSize: 13, fontVariant: ["tabular-nums"] }}>{b === null ? "Balance not read" : moneyShort(b)}</Text>
          </Pressable>
        );
      })}
    </View>
      <Text testID="account-caption" style={{ color: p["text-secondary"], fontSize: 13, lineHeight: 18 }}>{CAPTION[value]}</Text>
    </View>
  );
}

/* ---------- seals ---------- */

export function SealImage({ hash, height, table, size, label }: { hash: string; height: number; table: number; size: number; label?: string }) {
  const xml = useMemo(() => {
    try {
      return renderSvg(sealParams(hash, height, table), size);
    } catch {
      return null;
    }
  }, [hash, height, table, size]);
  return xml ? <SvgXml xml={xml} width={size} height={size} accessibilityLabel={label ?? `Seal of block ${height}`} /> : null;
}

/** The seal of the block that holds a payment, stamped when it arrives. Draws nothing while the block cannot be read: no placeholder seal. */
export function BlockSeal({ ctx, height, size = 168, caption }: { ctx: Ctx; height: number; size?: number; caption?: string }) {
  const p = usePalette();
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const load = useCallback(() => a.block(String(height)).then((b) => b.block), [a, height]);
  const { data } = usePoll(load, 60_000);
  if (!data || typeof data.table_id !== "number") return null;
  const ok = (() => {
    try {
      sealParams(data.hash, data.height, data.table_id);
      return true;
    } catch {
      return false;
    }
  })();
  if (!ok) return null;
  return (
    <View style={{ alignItems: "center", gap: SPACE[8] }} testID="block-seal">
      <Stamp id={data.hash} size={size}>
        <SealImage hash={data.hash} height={data.height} table={data.table_id} size={size} />
      </Stamp>
      <Text style={{ color: p["text-secondary"], fontSize: 13, textAlign: "center" }}>{caption ?? `Seal of block ${data.height.toLocaleString("en-US")}`}</Text>
    </View>
  );
}

/* ---------- small pieces ---------- */

/** A figure with a caption: the building block of the pulse card. */
export function Stat({ label, value, note, testID }: { label: string; value: string; note?: string | null; testID?: string }) {
  const p = usePalette();
  return (
    <View style={{ flex: 1, minWidth: 120, gap: 2 }}>
      <Text style={{ color: p["text-secondary"], fontSize: 14, lineHeight: 20 }}>{label}</Text>
      <Text testID={testID} style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 38, lineHeight: 44, fontVariant: ["tabular-nums"], letterSpacing: -1.2 }} numberOfLines={1} adjustsFontSizeToFit>
        {value}
      </Text>
      {note ? <Text style={{ color: p["text-secondary"], fontSize: 13, lineHeight: 18 }}>{note}</Text> : null}
    </View>
  );
}

/** The symbol of Swanomaly (packages/ui/src/Logo.tsx): the bell curve and its anomaly. */
export function Mark({ size = 22 }: { size?: number }) {
  const p = usePalette();
  return (
    <Svg width={Math.round(size * 1.6)} height={size} viewBox="0 0 160 100" aria-hidden accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <Path d="M12.5 85.25C15.83 85.15 19.17 85 22.5 84.38C28.5 83.28 34.5 80.68 40.5 70.83C43.17 66.46 45.83 60.62 48.5 53.84C53.83 40.28 59.17 22.87 64.5 16.99C65.83 15.52 67.17 14.75 68.5 14.75C69.83 14.75 71.17 15.52 72.5 16.99C77.83 22.87 83.17 40.28 88.5 53.84C91.17 60.62 93.83 66.46 96.5 70.83C102.5 80.68 108.5 83.28 114.5 84.38C117.83 85 121.17 85.15 124.5 85.25" fill="none" stroke={p.text} strokeWidth={11} strokeLinecap="round" strokeLinejoin="round" />
      <Circle cx={141.5} cy={22.25} r={11} fill={p.accent} />
    </Svg>
  );
}
