// Pieces shared by several screens of the mobile wallet.
import * as Clipboard from "expo-clipboard";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Pressable, Text, View } from "react-native";

import { swnm } from "@swanomaly/ui";
import { hybridExplanation, paymentCost } from "@swanomaly/wallet";

import { frame, money, moneyParts } from "./money.ts";
import { useCountUp } from "./motion.tsx";
import { DISPLAY, MONO, usePalette } from "./theme.ts";
import { Banner, Body, Icon } from "./ui.tsx";

/** The hybrid sentence with the size and fee taken from the wallet's fee rule, never typed here. */
export function HybridNote({ chainId, boxed }: { chainId: number; boxed?: boolean }) {
  const p = usePalette();
  const cost = paymentCost("hybrid", chainId);
  const text = hybridExplanation(cost, swnm(cost.fee));
  if (!boxed) return <Body muted small testID="hybrid-sentence">{text}</Body>;
  return (
    <View style={{ flexDirection: "row", gap: 12, padding: 14, borderWidth: 1, borderColor: p.hairline, borderRadius: 6, backgroundColor: p.bg }}>
      <View style={{ paddingTop: 2 }}>
        <Icon name="shield" size={20} />
      </View>
      <View style={{ flex: 1 }}>
        <Body muted small testID="hybrid-sentence">{text}</Body>
      </View>
    </View>
  );
}

/** A balance or an amount in the display face: whole part large, two decimals beside it, the rest quiet. Never invents a zero. */
export function Figure({ cygnets, size = 44, delta, testID, countKey }: { cygnets: number | bigint | null; size?: number; delta?: boolean; testID?: string; countKey?: string }) {
  const p = usePalette();
  const animated = useCountUp(cygnets === null || countKey === undefined ? null : Number(cygnets), countKey ?? "");
  const value = cygnets === null ? null : countKey !== undefined && animated !== null ? frame(animated) : moneyParts(cygnets);
  if (value === null) {
    return (
      <Text testID={testID} accessibilityLabel="Balance unknown" style={{ color: p["text-secondary"], fontFamily: DISPLAY, fontSize: size, fontWeight: "600" }}>
        —
      </Text>
    );
  }
  const sign = value.negative ? "\u2212" : delta ? "+" : "";
  const color = delta ? (value.negative ? p.text : p["proof-verified"]) : p.text;
  return (
    <Text testID={testID} accessibilityLabel={cygnets === null ? undefined : money(cygnets, { signed: delta })} style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "600", fontSize: size, lineHeight: size * 1.15, letterSpacing: -size * 0.02, fontVariant: ["tabular-nums"] }} numberOfLines={1} adjustsFontSizeToFit>
      <Text style={{ color }}>{sign}{value.whole}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: size * 0.62 }}>.{value.lead}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: size * 0.32, fontFamily: undefined, fontWeight: "600", letterSpacing: 0.5 }}>{"  "}SWNM</Text>
    </Text>
  );
}

/** Copy to the clipboard with a visible confirmation that lasts a moment. */
export function CopyButton({ text, label, onCopied }: { text: string; label: string; onCopied?: () => void }) {
  const p = usePalette();
  const [done, setDone] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={done ? "Copied" : label}
      onPress={() => {
        void Clipboard.setStringAsync(text);
        setDone(true);
        onCopied?.();
        timer.current = setTimeout(() => setDone(false), 2200);
      }}
      style={{ minHeight: 48, borderRadius: 6, borderWidth: 1, borderColor: done ? p["proof-verified"] : p["control-border"], flexDirection: "row", gap: 8, alignItems: "center", justifyContent: "center" }}
    >
      <Icon name={done ? "check" : "copy"} size={18} color={done ? p["proof-verified"] : p.text} />
      <Text style={{ color: p.text, fontWeight: "600", fontSize: 16 }}>{done ? "Copied" : label}</Text>
    </Pressable>
  );
}

/** A short address or hash in a line of text. */
export const shortAddress = (a: string) => (a.length <= 16 ? a : `${a.slice(0, 10)}…${a.slice(-4)}`);

export function Mono({ children, testID, size = 14 }: { children: ReactNode; testID?: string; size?: number }) {
  const p = usePalette();
  return <Text testID={testID} selectable style={{ color: p.text, fontFamily: MONO, fontSize: size, lineHeight: size * 1.5 }}>{children}</Text>;
}

/** The offline banner: what is wrong and what to do, with a retry. */
export function OfflineBanner({ updatedAt, onRetry, known }: { updatedAt: number | null; onRetry: () => void; known: boolean }) {
  const ago = updatedAt === null ? null : Math.max(1, Math.round((Date.now() - updatedAt) / 1000));
  return (
    <Banner
      tone="warning"
      title="You are offline"
      action={
        <Pressable accessibilityRole="button" accessibilityLabel="Try again" onPress={onRetry} style={{ minHeight: 44, justifyContent: "center", alignSelf: "flex-start" }}>
          <OfflineLink />
        </Pressable>
      }
    >
      {`The wallet cannot reach the network. ${known ? `Balances may be out of date${ago === null ? "" : `: last read ${ago} s ago`}. ` : "Your balance has not been read yet. "}Payments are paused until the connection is back.`}
    </Banner>
  );
}

function OfflineLink() {
  const p = usePalette();
  return <Text style={{ color: p.text, textDecorationLine: "underline", fontSize: 16 }}>Try again</Text>;
}

/** An amount with all eight decimals, as the review of a payment shows it: whole part large, decimals and unit quieter, never cut off. */
export function ExactAmount({ cygnets, size = 38, testID }: { cygnets: number | bigint; size?: number; testID?: string }) {
  const p = usePalette();
  const parts = moneyParts(cygnets, 8);
  return (
    <Text testID={testID} accessibilityLabel={money(cygnets)} style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "600", fontSize: size, lineHeight: size * 1.15, letterSpacing: -size * 0.02, fontVariant: ["tabular-nums"] }}>
      <Text>{parts.negative ? "\u2212" : ""}{parts.whole}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: size * 0.58 }}>.{parts.lead}</Text>
      <Text style={{ color: p["text-secondary"], fontSize: size * 0.34, fontFamily: undefined, letterSpacing: 0.5 }}>{"  "}SWNM</Text>
    </Text>
  );
}
