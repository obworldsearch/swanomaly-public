// The dark stage at the top of a screen: a scene of points that turns, with the title or the balance over it. A finger turns it too.
// It moves for a while and comes to rest, so an open wallet does not keep the phone busy; reduced motion shows it still.
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { AppState, PanResponder, StyleSheet, View, useWindowDimensions } from "react-native";
import { Circle, Defs, LinearGradient, Path, RadialGradient, Rect, Stop, Svg } from "react-native-svg";

import { LEVELS, type SceneKind, cloudOf, draw } from "./dots.ts";
import { useReducedMotion } from "./motion.tsx";
import { MAX_WIDTH, PAD, PALETTES, RADIUS, ThemeContext } from "./theme.ts";

const INK = PALETTES.ink;
const TINTS = [INK.text, "#7fe0c3"] as const;
const OPACITY = [0.2, 0.42, 0.7, 1] as const;
const WIDTH = [1.3, 1.6, 1.9, 2.3] as const;
/** Seconds of movement before the scene comes to rest, and the pictures drawn in one second. */
const MOVES_FOR = 24;
const PER_SECOND = 20;

export function Scene({ kind, cx = 0.5, cy = 0.5, zoom = 1, stir = 0 }: { kind: SceneKind; cx?: number; cy?: number; zoom?: number; stir?: number }) {
  const reduce = useReducedMotion();
  const cloud = cloudOf(kind);
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  const [now, setNow] = useState({ yaw: cloud.yaw, t: 0 });
  const left = useRef(MOVES_FOR);
  const hand = useRef(0);
  // A new block, or anything the caller counts in `stir`, sets the scene moving again.
  useEffect(() => void (left.current = MOVES_FOR), [stir, kind]);
  useEffect(() => {
    if (reduce) return;
    let awake = AppState.currentState !== "background";
    const sub = AppState.addEventListener("change", (s) => void (awake = s === "active"));
    const timer = setInterval(() => {
      const turned = hand.current;
      hand.current = 0;
      if (!awake || (left.current <= 0 && turned === 0)) return;
      const dt = 1 / PER_SECOND;
      left.current = turned !== 0 ? Math.max(left.current, 6) : left.current - dt;
      const pace = Math.max(0, Math.min(1, left.current / 4));
      setNow((v) => ({ yaw: v.yaw + cloud.speed * dt * pace + turned, t: v.t + dt * pace }));
    }, 1000 / PER_SECOND);
    return () => {
      clearInterval(timer);
      sub.remove();
    };
  }, [reduce, cloud]);
  // Only a sideways drag turns the scene: an upward one keeps scrolling the page.
  const pan = useMemo(() => {
    let last = 0;
    return PanResponder.create({
      onMoveShouldSetPanResponder: (_, g) => Math.abs(g.dx) > 8 && Math.abs(g.dx) > Math.abs(g.dy) * 1.5,
      onPanResponderGrant: () => void (last = 0),
      onPanResponderMove: (_, g) => {
        hand.current -= (g.dx - last) * 0.008;
        last = g.dx;
      },
    });
  }, []);
  const d = size ? draw(cloud, { ...size, cx, cy, zoom, yaw: now.yaw, t: now.t }) : null;
  return (
    <View {...pan.panHandlers} onLayout={(e) => setSize({ width: e.nativeEvent.layout.width, height: e.nativeEvent.layout.height })} accessibilityElementsHidden importantForAccessibility="no-hide-descendants" aria-hidden style={StyleSheet.absoluteFill}>
      {d && size ? (
        <Svg width={size.width} height={size.height}>
          <Defs>
            <RadialGradient id={`glow-${kind}`} cx={size.width * cx} cy={size.height * cy} rx={size.width * 0.7} ry={size.height * 0.62} gradientUnits="userSpaceOnUse">
              <Stop offset="0" stopColor="#2A2A3C" stopOpacity={0.75} />
              <Stop offset="1" stopColor="#2A2A3C" stopOpacity={0} />
            </RadialGradient>
          </Defs>
          <Rect width={size.width} height={size.height} fill={`url(#glow-${kind})`} />
          {d.paths.map((path, i) => (path ? <Path key={i} d={path} stroke={TINTS[i < LEVELS ? 0 : 1]} strokeOpacity={OPACITY[i % LEVELS]} strokeWidth={WIDTH[i % LEVELS]} strokeLinecap="round" fill="none" /> : null))}
          <Circle cx={d.mark.x} cy={d.mark.y} r={d.mark.r * 2.6} fill={INK.accent} opacity={0.18} />
          <Circle cx={d.mark.x} cy={d.mark.y} r={d.mark.r} fill={INK.accent} />
        </Svg>
      ) : null}
    </View>
  );
}

/** A full-width dark band with a scene; what it holds is always read in the dark theme. `top` is the empty room left for the scene. */
export function Stage({ kind, top, children, stir, above }: { kind: SceneKind; top: number; children: ReactNode; stir?: number; above?: ReactNode }) {
  const wide = useWindowDimensions().width > MAX_WIDTH;
  return (
    <ThemeContext.Provider value={INK}>
      <View style={{ marginHorizontal: -PAD, marginTop: -PAD, marginBottom: 4, backgroundColor: INK.bg, overflow: "hidden", borderBottomLeftRadius: wide ? RADIUS.lg : 0, borderBottomRightRadius: wide ? RADIUS.lg : 0 }}>
        <View style={{ position: "absolute", top: 0, left: 0, right: 0, height: top + 90 }}>
          <Scene kind={kind} cx={0.5} cy={0.46} stir={stir} />
          <View pointerEvents="none" style={StyleSheet.absoluteFill} aria-hidden>
            <Svg width="100%" height="100%" viewBox="0 0 100 100" preserveAspectRatio="none">
              <Defs>
                <LinearGradient id={`fade-${kind}`} x1="0" y1="0" x2="0" y2="1">
                  <Stop offset="0.5" stopColor={INK.bg} stopOpacity={0} />
                  <Stop offset="0.86" stopColor={INK.bg} stopOpacity={0.88} />
                  <Stop offset="1" stopColor={INK.bg} stopOpacity={1} />
                </LinearGradient>
              </Defs>
              <Path d="M0 0H100V100H0Z" fill={`url(#fade-${kind})`} />
            </Svg>
          </View>
        </View>
        <View pointerEvents="box-none" style={{ minHeight: top, paddingHorizontal: PAD, paddingTop: 12 }}>{above}</View>
        <View pointerEvents="box-none" style={{ paddingHorizontal: PAD, paddingBottom: 20, gap: 20 }}>{children}</View>
      </View>
    </ThemeContext.Provider>
  );
}
