// The look of the mobile wallet beyond the plain building blocks of ui.tsx: the aurora behind a live balance, the hero card, the
// block pulse, the account switcher, the sparkline and the seal of the block that holds a payment. Colours, radii and spacing come
// from the token themes; every moving part has a still version for reduced motion that carries the same information.
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Animated, Easing, Pressable, StyleSheet, Text, View } from "react-native";
import { Circle, Defs, LinearGradient, Path, RadialGradient, Stop, Svg, SvgXml } from "react-native-svg";

import { renderSvg, sealParams } from "@swanomaly/seal";
import { sparkPath } from "@swanomaly/ui";
import type { AccountKind } from "@swanomaly/wallet";

import { api } from "./api.ts";
import { usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { moneyShort } from "./money.ts";
import { Stamp, useReducedMotion } from "./motion.tsx";
import { DISPLAY, MONO, PALETTES, RADIUS, SPACE, usePalette } from "./theme.ts";
import { Icon, type IconName } from "./ui.tsx";

/* ---------- light ---------- */

/** The aurora behind a screen: one soft pool of the live colour at the top. Decorative, still, never behind text that needs contrast on its own. */
export function Backdrop({ strength = 1 }: { strength?: number }) {
  const p = usePalette();
  const dark = p === PALETTES.ink;
  const live = dark ? 0.16 : 0.22;
  return (
    <View pointerEvents="none" accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={[StyleSheet.absoluteFill, { overflow: "hidden" }]}>
      <Svg width="100%" height={420} viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
        <Defs>
          <RadialGradient id="aur" cx="30" cy="-6" rx="78" ry="62" gradientUnits="userSpaceOnUse">
            <Stop offset="0" stopColor={p.live} stopOpacity={live * strength} />
            <Stop offset="1" stopColor={p.live} stopOpacity={0} />
          </RadialGradient>
          <RadialGradient id="aur2" cx="104" cy="14" rx="52" ry="40" gradientUnits="userSpaceOnUse">
            <Stop offset="0" stopColor={p.accent} stopOpacity={(dark ? 0.1 : 0.07) * strength} />
            <Stop offset="1" stopColor={p.accent} stopOpacity={0} />
          </RadialGradient>
        </Defs>
        <Path d="M0 0H100V100H0Z" fill="url(#aur)" />
        <Path d="M0 0H100V100H0Z" fill="url(#aur2)" />
      </Svg>
    </View>
  );
}

/** A card that holds the one figure a screen is about: a pool of light inside it, a hairline around it. */
export function Hero({ children, live }: { children: ReactNode; live?: boolean }) {
  const p = usePalette();
  return (
    <View style={{ backgroundColor: p.surface, borderColor: p.hairline, borderWidth: 1, borderRadius: RADIUS.lg, padding: SPACE[20], gap: SPACE[16], overflow: "hidden" }}>
      <View pointerEvents="none" style={[StyleSheet.absoluteFill]} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
        <Svg width="100%" height="100%" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
          <Defs>
            <RadialGradient id="heroGlow" cx="86" cy="-4" rx="70" ry="60" gradientUnits="userSpaceOnUse">
              <Stop offset="0" stopColor={live ? p.live : p["text-secondary"]} stopOpacity={live ? 0.2 : 0.08} />
              <Stop offset="1" stopColor={live ? p.live : p["text-secondary"]} stopOpacity={0} />
            </RadialGradient>
            <LinearGradient id="heroEdge" x1="0" y1="0" x2="0" y2="1">
              <Stop offset="0" stopColor={p.text} stopOpacity={0.05} />
              <Stop offset="0.35" stopColor={p.text} stopOpacity={0} />
            </LinearGradient>
          </Defs>
          <Path d="M0 0H100V100H0Z" fill="url(#heroGlow)" />
          <Path d="M0 0H100V100H0Z" fill="url(#heroEdge)" />
        </Svg>
      </View>
      {children}
    </View>
  );
}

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
    <View style={{ gap: SPACE[8] }}>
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
            style={({ pressed }) => ({ flex: 1, minWidth: 0, minHeight: 64, borderRadius: RADIUS.md, borderWidth: on ? 2 : 1, borderColor: on ? p.text : p["control-border"], backgroundColor: on ? p.selected : "transparent", paddingHorizontal: on ? 11 : 12, paddingVertical: on ? 7 : 8, gap: 2, opacity: pressed ? 0.8 : 1 })}
          >
            <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
              <Icon name={k === "hybrid" ? "shield" : "lock"} size={14} color={k === "hybrid" ? p["proof-verified"] : p["text-secondary"]} />
              <Text style={{ color: p.text, fontWeight: "600", fontSize: 14 }}>{KIND_LABEL[k]}</Text>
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

/** A section title with its icon, above a card. */
export function SectionTitle({ icon, children, aside }: { icon: IconName; children: string; aside?: ReactNode }) {
  const p = usePalette();
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: 28 }}>
      <Icon name={icon} size={18} color={p["text-secondary"]} />
      <Text accessibilityRole="header" aria-level={2} style={{ flex: 1, color: p.text, fontFamily: DISPLAY, fontWeight: "600", fontSize: 18, letterSpacing: -0.2 }}>{children}</Text>
      {aside}
    </View>
  );
}

/** A figure with a caption: the building block of the pulse card. */
export function Stat({ label, value, note, testID }: { label: string; value: string; note?: string | null; testID?: string }) {
  const p = usePalette();
  return (
    <View style={{ flex: 1, minWidth: 120, gap: 2 }}>
      <Text style={{ color: p["text-secondary"], fontSize: 12, letterSpacing: 1, textTransform: "uppercase", fontWeight: "600" }}>{label}</Text>
      <Text testID={testID} style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "600", fontSize: 26, lineHeight: 32, fontVariant: ["tabular-nums"], letterSpacing: -0.4 }} numberOfLines={1} adjustsFontSizeToFit>
        {value}
      </Text>
      {note ? <Text style={{ color: p["text-secondary"], fontSize: 13, lineHeight: 18 }}>{note}</Text> : null}
    </View>
  );
}

/** A mark for the header: a ring and a seal-like rosette, drawn in the text colour. */
export function Mark({ size = 28 }: { size?: number }) {
  const p = usePalette();
  const petals = Array.from({ length: 8 }, (_, i) => {
    const a = (i / 8) * Math.PI * 2;
    return `${i === 0 ? "M" : "L"}${(12 + Math.cos(a) * 6.2).toFixed(2)} ${(12 + Math.sin(a) * 6.2).toFixed(2)}`;
  }).join(" ");
  return (
    <Svg width={size} height={size} viewBox="0 0 24 24" aria-hidden accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <Circle cx={12} cy={12} r={10.4} stroke={p.text} strokeWidth={1.4} fill="none" />
      <Path d={`${petals} Z`} stroke={p["text-secondary"]} strokeWidth={1} fill="none" />
      <Circle cx={12} cy={12} r={2.6} fill={p.accent} />
    </Svg>
  );
}
