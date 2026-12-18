// The status mark of a payment: a calm ring that says sending, pending, confirmed or not sent. Confirming closes the ring
// and draws a check with one soft halo (about a second); reduced motion shows the final state at once. No confetti.
import { useEffect, useRef } from "react";
import { Animated, Easing, Text, View } from "react-native";

import { useReducedMotion } from "./motion.tsx";
import { usePalette } from "./theme.ts";
import { Icon } from "./ui.tsx";

export type PaymentState = "sending" | "pending" | "confirmed" | "failed";

export function StatusMark({ state, size = 96 }: { state: PaymentState; size?: number }) {
  const p = usePalette();
  const reduce = useReducedMotion();
  const spin = useRef(new Animated.Value(0)).current;
  const pop = useRef(new Animated.Value(state === "confirmed" ? 1 : 0)).current;
  const halo = useRef(new Animated.Value(0)).current;
  const breathe = useRef(new Animated.Value(0)).current;

  useEffect(() => {
    if (reduce) {
      pop.setValue(state === "sending" || state === "pending" ? 0 : 1);
      return;
    }
    if (state === "sending") {
      const loop = Animated.loop(Animated.timing(spin, { toValue: 1, duration: 1100, easing: Easing.linear, useNativeDriver: true }));
      loop.start();
      return () => loop.stop();
    }
    if (state === "pending") {
      const loop = Animated.loop(Animated.sequence([Animated.timing(breathe, { toValue: 1, duration: 1400, easing: Easing.inOut(Easing.quad), useNativeDriver: true }), Animated.timing(breathe, { toValue: 0, duration: 1400, easing: Easing.inOut(Easing.quad), useNativeDriver: true })]));
      loop.start();
      return () => loop.stop();
    }
    pop.setValue(0);
    halo.setValue(0);
    Animated.parallel([
      Animated.timing(pop, { toValue: 1, duration: 650, easing: Easing.bezier(0.2, 0, 0, 1), useNativeDriver: true }),
      Animated.sequence([Animated.delay(250), Animated.timing(halo, { toValue: 1, duration: 1100, easing: Easing.out(Easing.quad), useNativeDriver: true })]),
    ]).start();
    return undefined;
  }, [state, reduce, spin, pop, halo, breathe]);

  const color = state === "failed" ? p.danger : state === "confirmed" ? p["proof-verified"] : state === "pending" ? p["proof-pending"] : p["text-secondary"];
  const ring = { width: size, height: size, borderRadius: size / 2, borderWidth: 3 };
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={{ width: size * 1.5, height: size * 1.5, alignItems: "center", justifyContent: "center", alignSelf: "center" }}>
      {state === "confirmed" ? (
        <Animated.View style={{ position: "absolute", ...ring, borderColor: color, opacity: reduce ? 0 : halo.interpolate({ inputRange: [0, 1], outputRange: [0.5, 0] }), transform: [{ scale: halo.interpolate({ inputRange: [0, 1], outputRange: [1, 1.45] }) }] }} />
      ) : null}
      {state === "sending" ? (
        <Animated.View style={{ ...ring, borderColor: p.hairline, borderTopColor: color, transform: [{ rotate: spin.interpolate({ inputRange: [0, 1], outputRange: ["0deg", "360deg"] }) }] }} />
      ) : (
        <Animated.View style={{ ...ring, borderColor: color, alignItems: "center", justifyContent: "center", opacity: state === "pending" && !reduce ? breathe.interpolate({ inputRange: [0, 1], outputRange: [0.55, 1] }) : 1, transform: state === "confirmed" && !reduce ? [{ scale: pop.interpolate({ inputRange: [0, 1], outputRange: [0.86, 1] }) }] : [] }}>
          {state === "confirmed" ? (
            <Animated.View style={{ opacity: pop, transform: [{ scale: pop }] }}>
              <Icon name="check" size={size * 0.46} color={color} />
            </Animated.View>
          ) : state === "failed" ? (
            <Icon name="x" size={size * 0.42} color={color} />
          ) : (
            <Icon name="send" size={size * 0.34} color={color} />
          )}
        </Animated.View>
      )}
    </View>
  );
}

/** A proof-status pill: the colour never stands alone, the label says it. */
export function StatusPill({ status, label, testID }: { status: "verified" | "pending" | "rejected" | "stale"; label: string; testID?: string }) {
  const p = usePalette();
  const color = { verified: p["proof-verified"], pending: p["proof-pending"], rejected: p["proof-rejected"], stale: p["proof-stale"] }[status];
  const icon = { verified: "shield", pending: "refresh", rejected: "x", stale: "alert" }[status] as "shield" | "refresh" | "x" | "alert";
  return (
    <View testID={testID} accessible accessibilityRole="text" accessibilityLabel={label} accessibilityLiveRegion="polite" style={{ flexDirection: "row", alignItems: "center", gap: 6, alignSelf: "flex-start", borderWidth: 1, borderColor: color, borderRadius: 999, paddingVertical: 4, paddingHorizontal: 10 }}>
      <Icon name={icon} size={14} color={color} />
      <Text style={{ color: p.text, fontSize: 13, fontWeight: "600" }}>{label}</Text>
    </View>
  );
}
