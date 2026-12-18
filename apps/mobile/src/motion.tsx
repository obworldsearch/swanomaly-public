// Motion for the mobile app (§16.7, ADR 0046) with React Native's Animated: the Seal Stamp, the
// screen rise, and wax chips. Durations and easings follow the tokens; reduced motion skips them.
import { type ReactNode, useEffect, useRef, useState } from "react";
import { AccessibilityInfo, Animated, Easing, Text, View } from "react-native";

import { usePalette, DISPLAY } from "./theme.ts";

const ENTER = Easing.bezier(0.2, 0, 0, 1);

export function useReducedMotion(): boolean {
  const [reduce, setReduce] = useState(false);
  useEffect(() => {
    void AccessibilityInfo.isReduceMotionEnabled().then(setReduce);
    const sub = AccessibilityInfo.addEventListener("reduceMotionChanged", setReduce);
    return () => sub.remove();
  }, []);
  return reduce;
}

/** Seal Stamp: the seal drops, squashes slightly and settles; a ripple ring spreads. */
export function Stamp({ id, size, children }: { id: string; size: number; children: ReactNode }) {
  const reduce = useReducedMotion();
  const drop = useRef(new Animated.Value(0)).current;
  const ripple = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    drop.setValue(reduce ? 1 : 0);
    ripple.setValue(0);
    if (reduce) return;
    Animated.parallel([
      Animated.timing(drop, { toValue: 1, duration: 900, easing: ENTER, useNativeDriver: true }),
      Animated.sequence([Animated.delay(380), Animated.timing(ripple, { toValue: 1, duration: 900, easing: Easing.bezier(0.4, 0, 1, 1), useNativeDriver: true })]),
    ]).start();
  }, [id, reduce, drop, ripple]);
  const p = usePalette();
  return (
    <View style={{ width: size, height: size, alignItems: "center", justifyContent: "center" }}>
      <Animated.View
        pointerEvents="none"
        style={{
          position: "absolute",
          width: size * 0.92,
          height: size * 0.92,
          borderRadius: size,
          borderWidth: 2,
          borderColor: p.accent,
          opacity: ripple.interpolate({ inputRange: [0, 1], outputRange: [0.5, 0] }),
          transform: [{ scale: ripple.interpolate({ inputRange: [0, 1], outputRange: [0.82, 1.3] }) }],
        }}
      />
      <Animated.View
        style={{
          opacity: drop.interpolate({ inputRange: [0, 0.45, 1], outputRange: [0, 1, 1] }),
          transform: [
            { translateY: drop.interpolate({ inputRange: [0, 0.45, 1], outputRange: [-size * 0.35, 0, 0] }) },
            { scaleX: drop.interpolate({ inputRange: [0, 0.45, 0.58, 0.72, 1], outputRange: [1.18, 1.02, 1.06, 0.98, 1] }) },
            { scaleY: drop.interpolate({ inputRange: [0, 0.45, 0.58, 0.72, 1], outputRange: [1.18, 1.02, 0.93, 1.02, 1] }) },
            { rotate: drop.interpolate({ inputRange: [0, 0.45, 1], outputRange: ["-6deg", "0deg", "0deg"] }) },
          ],
        }}
      >
        {children}
      </Animated.View>
    </View>
  );
}

/** A screen rises into place (700 ms, ease-enter). */
export function Rise({ children, delay = 0 }: { children: ReactNode; delay?: number }) {
  const reduce = useReducedMotion();
  const v = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    if (reduce) {
      v.setValue(1);
      return;
    }
    Animated.timing(v, { toValue: 1, duration: 700, delay, easing: ENTER, useNativeDriver: true }).start();
  }, [reduce, delay, v]);
  return (
    <Animated.View style={{ opacity: v, transform: [{ translateY: v.interpolate({ inputRange: [0, 1], outputRange: [12, 0] }) }], gap: 16 }}>{children}</Animated.View>
  );
}

/** Status Wax chip (§16.8): a wax mark with its label; colour never stands alone. */
export function WaxChip({ tone, label }: { tone: "ok" | "warn" | "bad" | "live" | "neutral"; label: string }) {
  const p = usePalette();
  const wax = { ok: p.success, warn: p.warning, bad: p.danger, live: p.live, neutral: p["text-secondary"] }[tone];
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6, alignSelf: "flex-start", borderWidth: 1, borderColor: p.hairline, borderRadius: 999, paddingVertical: 2, paddingLeft: 4, paddingRight: 10 }}>
      <View style={{ width: 14, height: 14, borderTopLeftRadius: 7, borderTopRightRadius: 8, borderBottomLeftRadius: 8, borderBottomRightRadius: 6, backgroundColor: wax }} />
      <Text style={{ color: p.text, fontSize: 12 }}>{label}</Text>
    </View>
  );
}

/** Engraved capital label (§16.4: +8% letter spacing; wordmark at 0.32 em). */
export function Engraved({ children, wide }: { children: ReactNode; wide?: boolean }) {
  const p = usePalette();
  return <Text style={{ color: p["text-secondary"], fontSize: 12, letterSpacing: wide ? 4 : 1, textTransform: "uppercase", fontFamily: DISPLAY }}>{children}</Text>;
}

/** The last value each balance showed in this session: the count-up from zero happens once, later visits start there. */
const shown = new Map<string, number>();

/**
 * A figure that rolls to its value: from zero the first time it is known (about 1.1 s, a long settle), from the value on screen
 * afterwards (0.6 s). `null` while the value is unknown: it is never turned into 0. Reduced motion shows the value at once.
 */
export function useCountUp(target: number | null, key: string): number | null {
  const reduce = useReducedMotion();
  const [value, setValue] = useState<number | null>(() => (target === null ? null : (shown.get(key) ?? 0)));
  const from = useRef<number | null>(value);
  useEffect(() => {
    if (target === null) return;
    const start = from.current ?? 0;
    if (reduce || start === target) {
      shown.set(key, target);
      from.current = target;
      setValue(target);
      return;
    }
    const ms = shown.has(key) ? 600 : 1100;
    const t0 = Date.now();
    let raf = 0;
    const step = () => {
      const p = Math.min(1, (Date.now() - t0) / ms);
      const v = Math.round(start + (target - start) * (1 - (1 - p) ** 4));
      from.current = v;
      setValue(v);
      if (p < 1) raf = requestAnimationFrame(step);
      else shown.set(key, target);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [target, key, reduce]);
  return target === null ? null : (value ?? target);
}
