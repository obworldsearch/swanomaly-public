// React Native building blocks on the design tokens (§17.7): the same roles as the web wallet's component library, sized for
// a thumb (44 pt targets), with the same words, tones and focus colour. No value here is invented: colours, radii and spacing
// come from the token themes through ./theme.ts.
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Animated, Easing, Pressable, Text, TextInput, type TextInputProps, View } from "react-native";
import { Path, Svg } from "react-native-svg";

import { chunkAddress } from "@swanomaly/wallet";

import type { SceneKind } from "./dots.ts";
import { Stage } from "./Stage.tsx";
import { DISPLAY, MONO, RADIUS, SPACE, usePalette } from "./theme.ts";
import { useReducedMotion } from "./motion.tsx";

/* ---------- icons ---------- */

const ICONS = {
  home: "M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z",
  send: "M22 2 11 13M22 2l-7 20-4-9-9-4z",
  receive: "M17 7 7 17M17 17H7V7",
  activity: "M22 12h-4l-3 9L9 3l-3 9H2",
  rigs: "M9 9h6v6H9zM4 4h16v16H4zM9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3",
  explore: "M12 2 2 7l10 5 10-5zM2 17l10 5 10-5M2 12l10 5 10-5",
  settings: "M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6",
  lock: "M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4",
  check: "M20 6 9 17l-5-5",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  alert: "M12 3 2 20h20zM12 10v4M12 17.5v.01",
  left: "M19 12H5M12 19l-7-7 7-7",
  right: "M5 12h14M12 5l7 7-7 7",
  up: "M12 19V5M5 12l7-7 7 7",
  down: "M12 5v14M19 12l-7 7-7-7",
  shield: "M12 2 4 5v6c0 5 3.5 9 8 11 4.5-2 8-6 8-11V5zM9 12l2 2 4-4",
  x: "M18 6 6 18M6 6l12 12",
  refresh: "M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5",
  external: "M14 3h7v7M21 3 10 14M19 14v6H4V5h6",
  eye: "M1 12s4-8 11-8 11 8 11 8-4 8-11 8S1 12 1 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  inbox: "M22 12h-6l-2 3h-4l-2-3H2M5.5 5h13L22 12v7H2v-7z",
  plus: "M12 5v14M5 12h14",
  scan: "M3 7V4h3M18 4h3v3M21 17v3h-3M6 20H3v-3M7 12h10",
} as const;
export type IconName = keyof typeof ICONS;

export function Icon({ name, size = 20, color }: { name: IconName; size?: number; color?: string }) {
  const p = usePalette();
  return (
    <Svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color ?? p.text} strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" accessibilityElementsHidden importantForAccessibility="no-hide-descendants" aria-hidden>
      <Path d={ICONS[name]} />
    </Svg>
  );
}

/* ---------- text ---------- */

/** The title of a screen. With a `scene` it stands on the dark stage at the top, with the way back over the scene. */
export function H1({ children, lead, scene, back }: { children: ReactNode; lead?: string; scene?: SceneKind; back?: { label: string; onPress: () => void } }) {
  if (!scene) return <Title lead={lead}>{children}</Title>;
  return (
    <Stage kind={scene} top={176} above={back ? <Button kind="ghost" icon="left" label={back.label} onPress={back.onPress} /> : null}>
      <Title lead={lead}>{children}</Title>
    </Stage>
  );
}

function Title({ children, lead }: { children: ReactNode; lead?: string | undefined }) {
  const p = usePalette();
  return (
    <View style={{ gap: SPACE[12] }}>
      <Text style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 42, lineHeight: 45, letterSpacing: -1.5 }} accessibilityRole="header" aria-level={1}>
        {children}
      </Text>
      {lead ? <Text style={{ color: p["text-secondary"], fontSize: 17, lineHeight: 25 }}>{lead}</Text> : null}
    </View>
  );
}

/** A heading for screen readers only, for a screen whose visible title is a card heading. */
export function HiddenH1({ children }: { children: string }) {
  return (
    <Text accessibilityRole="header" aria-level={1} style={{ position: "absolute", width: 1, height: 1, overflow: "hidden", opacity: 0 }}>
      {children}
    </Text>
  );
}

export function Body({ children, muted, mono, testID, small, strong }: { children: ReactNode; muted?: boolean; mono?: boolean; testID?: string; small?: boolean; strong?: boolean }) {
  const p = usePalette();
  return (
    <Text testID={testID} style={{ color: muted ? p["text-secondary"] : p.text, fontSize: small ? 14 : 16, lineHeight: small ? 20 : 24, fontFamily: mono ? MONO : undefined, fontWeight: strong ? "600" : "400" }}>
      {children}
    </Text>
  );
}

/** A small label above a value. */
export function Eyebrow({ children }: { children: ReactNode }) {
  const p = usePalette();
  return <Text style={{ color: p["text-secondary"], fontSize: 14, lineHeight: 20 }}>{children}</Text>;
}

/* ---------- surfaces ---------- */

/** One part of a screen: a thin line, a title, and room. Only a warning gets a frame. */
export function Card({ title, children, tone }: { title?: string; children: ReactNode; tone?: "danger" | "warning" }) {
  const p = usePalette();
  const frame = tone ? { borderWidth: 1, borderColor: tone === "danger" ? p.danger : p.warning, borderRadius: RADIUS.lg, padding: SPACE[20] } : { borderTopWidth: 1, borderTopColor: p.hairline, paddingTop: SPACE[24], paddingBottom: SPACE[8] };
  return (
    <View style={{ ...frame, gap: SPACE[16] }}>
      {title ? (
        <Text style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 26, lineHeight: 31, letterSpacing: -0.6 }} accessibilityRole="header" aria-level={2}>
          {title}
        </Text>
      ) : null}
      {children}
    </View>
  );
}

/** A label and a value on one row of a list of facts; `strong` for the line that matters most. */
export function Fact({ label, children, strong, last }: { label: string; children: ReactNode; strong?: boolean; last?: boolean }) {
  const p = usePalette();
  return (
    <View style={{ paddingVertical: SPACE[12], borderBottomWidth: last ? 0 : 1, borderBottomColor: p.hairline, gap: SPACE[4] }}>
      <Text style={{ color: p["text-secondary"], fontSize: 14 }}>{label}</Text>
      {typeof children === "string" ? <Text style={{ color: p.text, fontSize: strong ? 18 : 16, fontWeight: strong ? "600" : "400" }}>{children}</Text> : children}
    </View>
  );
}

export type Tone = "danger" | "warning" | "success" | "info";
export function Banner({ tone = "info", title, children, action }: { tone?: Tone; title?: string; children?: ReactNode; action?: ReactNode }) {
  const p = usePalette();
  const color = { danger: p.danger, warning: p.warning, success: p.success, info: p["text-secondary"] }[tone];
  const urgent = tone === "danger";
  return (
    <View accessibilityRole={urgent ? "alert" : undefined} accessibilityLiveRegion={urgent ? "assertive" : "polite"} style={{ flexDirection: "row", gap: SPACE[12], padding: SPACE[16], borderRadius: RADIUS.md, borderWidth: 1, borderColor: color, backgroundColor: p.bg }}>
      <View style={{ paddingTop: 2 }}>
        <Icon name={tone === "success" ? "check" : tone === "info" ? "shield" : "alert"} size={20} color={color} />
      </View>
      <View style={{ flex: 1, gap: SPACE[4] }}>
        {title ? <Text style={{ color: p.text, fontWeight: "600", fontSize: 16, lineHeight: 22 }}>{title}</Text> : null}
        {typeof children === "string" ? <Text style={{ color: p["text-secondary"], fontSize: 15, lineHeight: 22 }}>{children}</Text> : children}
        {action}
      </View>
    </View>
  );
}

/** Kept for the screens written before the redesign. */
export function Alert({ children }: { children: ReactNode }) {
  return <Banner tone="danger">{children as string}</Banner>;
}

export function Badge({ children, tone = "neutral", icon }: { children: ReactNode; tone?: "neutral" | "success"; icon?: IconName }) {
  const p = usePalette();
  const c = tone === "success" ? p["proof-verified"] : p["text-secondary"];
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6, alignSelf: "flex-start", borderWidth: 1, borderColor: p.hairline, borderRadius: 999, paddingVertical: 3, paddingHorizontal: 10 }}>
      {icon ? <Icon name={icon} size={14} color={c} /> : null}
      <Text style={{ color: c === p["text-secondary"] ? p.text : p.text, fontSize: 13, fontWeight: "600" }}>{children}</Text>
    </View>
  );
}

/* ---------- controls ---------- */

export type ButtonKind = "primary" | "secondary" | "ghost" | "critical" | "danger";
export function Button({
  label,
  onPress,
  kind = "primary",
  disabled,
  onLongPress,
  testID,
  icon,
  iconEnd,
  grow,
}: {
  label: string;
  onPress?: () => void;
  kind?: ButtonKind;
  disabled?: boolean;
  onLongPress?: () => void;
  testID?: string;
  icon?: IconName;
  iconEnd?: IconName;
  /** Share a row with another button. */
  grow?: boolean;
}) {
  const p = usePalette();
  const [focus, setFocus] = useState(false);
  const bg = { primary: p.text, secondary: "transparent", ghost: "transparent", critical: p["critical-action"], danger: p.danger }[kind];
  const fg = { primary: p.bg, secondary: p.text, ghost: p.text, critical: p["critical-action-text"], danger: p.bg }[kind];
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: !!disabled }}
      disabled={disabled}
      onPress={onPress}
      onLongPress={onLongPress}
      delayLongPress={1_200}
      onFocus={() => setFocus(true)}
      onBlur={() => setFocus(false)}
      style={({ pressed }) => ({
        backgroundColor: bg,
        opacity: disabled ? 0.45 : pressed ? 0.82 : 1,
        borderRadius: 999,
        minHeight: kind === "ghost" ? 44 : 54,
        paddingHorizontal: kind === "ghost" ? 0 : grow ? SPACE[12] : SPACE[20],
        flexDirection: "row",
        gap: SPACE[8],
        alignItems: "center",
        justifyContent: "center",
        borderWidth: kind === "secondary" ? 1 : 0,
        borderColor: p["control-border"],
        alignSelf: kind === "ghost" && !grow ? "flex-start" : undefined,
        flexGrow: grow ? 1 : 0,
        flexBasis: grow ? 0 : undefined,
        outlineColor: p.focus,
        outlineWidth: focus ? 2 : 0,
        outlineOffset: 2,
      })}
    >
      {icon ? <Icon name={icon} size={18} color={fg} /> : null}
      <Text style={{ color: fg, fontWeight: "600", fontSize: 16, flexShrink: 1, textAlign: "center" }}>{label}</Text>
      {iconEnd ? <Icon name={iconEnd} size={18} color={fg} /> : null}
    </Pressable>
  );
}

export function Field({
  label,
  hint,
  error,
  mono,
  suffix,
  right,
  rows,
  ...input
}: TextInputProps & { label: string; hint?: string | undefined; error?: string | null | undefined; mono?: boolean; suffix?: string; right?: ReactNode; rows?: number }) {
  const p = usePalette();
  const [focus, setFocus] = useState(false);
  return (
    <View style={{ gap: SPACE[8] }}>
      <Text style={{ color: p.text, fontWeight: "600", fontSize: 15 }}>{label}</Text>
      <View style={{ flexDirection: "row", alignItems: "center", backgroundColor: p.bg, borderRadius: RADIUS.md, borderWidth: focus || error ? 2 : 1, borderColor: error ? p.danger : focus ? p.focus : p["control-border"], paddingHorizontal: focus || error ? 15 : 16 }}>
        <TextInput
          accessibilityLabel={label}
          autoCapitalize="none"
          autoCorrect={false}
          placeholderTextColor={p["text-secondary"]}
          {...input}
          onFocus={(e) => {
            setFocus(true);
            input.onFocus?.(e);
          }}
          onBlur={(e) => {
            setFocus(false);
            input.onBlur?.(e);
          }}
          style={[{ flex: 1, color: p.text, minHeight: 52, fontSize: 17, fontFamily: mono ? MONO : undefined, outlineWidth: 0, ...({ outlineStyle: "none" } as object), paddingVertical: 10 }, input.multiline ? { minHeight: rows ? rows * 24 + 20 : 120, textAlignVertical: "top" } : null]}
        />
        {suffix ? <Text style={{ color: p["text-secondary"], fontSize: 14, fontWeight: "600", paddingLeft: SPACE[8] }}>{suffix}</Text> : null}
        {right}
      </View>
      {error ? (
        <View accessibilityRole="alert" style={{ flexDirection: "row", gap: 6, alignItems: "flex-start" }}>
          <View style={{ paddingTop: 2 }}>
            <Icon name="alert" size={14} color={p.danger} />
          </View>
          <Text style={{ color: p.danger, fontSize: 14, lineHeight: 20, flex: 1 }}>{error}</Text>
        </View>
      ) : hint ? (
        <Text style={{ color: p["text-secondary"], fontSize: 14, lineHeight: 20 }}>{hint}</Text>
      ) : null}
    </View>
  );
}

export function Segmented<T extends string>({ label, options, value, onChange }: { label: string; options: { value: T; label: string }[]; value: T; onChange: (v: T) => void }) {
  const p = usePalette();
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel={label} style={{ flexDirection: "row", borderWidth: 1, borderColor: p["control-border"], borderRadius: 27, padding: 3, gap: 2 }}>
      {options.map((o) => {
        const on = o.value === value;
        return (
          <Pressable key={o.value} accessibilityRole="radio" accessibilityLabel={o.label} accessibilityState={{ checked: on }} aria-checked={on} onPress={() => onChange(o.value)} style={{ flex: 1, minHeight: 44, alignItems: "center", justifyContent: "center", paddingHorizontal: 12, paddingVertical: 6, borderRadius: 23, backgroundColor: on ? p.text : "transparent" }}>
            <Text style={{ textAlign: "center", color: on ? p.bg : p.text, fontWeight: on ? "600" : "400", fontSize: 15 }}>{o.label}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

/** A switch with its label and a line of help. */
export function Toggle({ label, help, value, onChange, testID }: { label: string; help?: string; value: boolean; onChange: (v: boolean) => void; testID?: string }) {
  const p = usePalette();
  return (
    <Pressable testID={testID} accessibilityRole="switch" accessibilityLabel={label} accessibilityState={{ checked: value }} aria-checked={value} onPress={() => onChange(!value)} style={{ flexDirection: "row", gap: SPACE[12], alignItems: "center", minHeight: 48 }}>
      <View style={{ flex: 1, gap: 2 }}>
        <Text style={{ color: p.text, fontWeight: "600", fontSize: 16 }}>{label}</Text>
        {help ? <Text style={{ color: p["text-secondary"], fontSize: 14, lineHeight: 20 }}>{help}</Text> : null}
      </View>
      <View style={{ width: 48, height: 28, borderRadius: 14, backgroundColor: value ? p["proof-verified"] : p.selected, borderWidth: 1, borderColor: value ? p["proof-verified"] : p["control-border"], justifyContent: "center", paddingHorizontal: 2 }}>
        <View style={{ width: 22, height: 22, borderRadius: 11, backgroundColor: value ? p.bg : p.text, alignSelf: value ? "flex-end" : "flex-start" }} />
      </View>
    </Pressable>
  );
}

/** A checkbox with its label. */
export function Check({ label, value, onChange, testID }: { label: string; value: boolean; onChange: (v: boolean) => void; testID?: string }) {
  const p = usePalette();
  return (
    <Pressable testID={testID} accessibilityRole="checkbox" accessibilityLabel={label} accessibilityState={{ checked: value }} aria-checked={value} onPress={() => onChange(!value)} style={{ flexDirection: "row", gap: SPACE[12], alignItems: "center", minHeight: 48 }}>
      <View style={{ width: 24, height: 24, borderRadius: RADIUS.sm, borderWidth: 2, borderColor: value ? p.text : p["control-border"], backgroundColor: value ? p.text : "transparent", alignItems: "center", justifyContent: "center" }}>
        {value ? <Icon name="check" size={16} color={p.bg} /> : null}
      </View>
      <Text style={{ color: p.text, fontSize: 16, lineHeight: 22, flex: 1 }}>{label}</Text>
    </Pressable>
  );
}

/** A link-looking action inside text. */
export function TextLink({ label, onPress, testID }: { label: string; onPress: () => void; testID?: string }) {
  const p = usePalette();
  return (
    <Pressable testID={testID} accessibilityRole="link" accessibilityLabel={label} onPress={onPress} style={{ minHeight: 44, justifyContent: "center", alignSelf: "flex-start" }}>
      <Text style={{ color: p.text, fontSize: 16, textDecorationLine: "underline" }}>{label}</Text>
    </Pressable>
  );
}

/** A disclosure: the title always shows, the body opens on a press. */
export function Details({ title, children, open: initial = false, testID }: { title: string; children: ReactNode; open?: boolean; testID?: string }) {
  const p = usePalette();
  const [open, setOpen] = useState(initial);
  return (
    <View style={{ borderTopWidth: 1, borderTopColor: p.hairline }}>
      <Pressable testID={testID} accessibilityRole="button" accessibilityState={{ expanded: open }} onPress={() => setOpen(!open)} style={{ minHeight: 48, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <Text style={{ color: p.text, fontSize: 16, fontWeight: "600", flex: 1 }}>{title}</Text>
        <View style={{ transform: [{ rotate: open ? "-90deg" : "90deg" }] }}>
          <Icon name="right" size={18} color={p["text-secondary"]} />
        </View>
      </Pressable>
      {open ? <View style={{ gap: SPACE[12], paddingBottom: SPACE[12] }}>{children}</View> : null}
    </View>
  );
}

/* ---------- recovery phrase, addresses ---------- */

export function Words({ phrase }: { phrase: string }) {
  const p = usePalette();
  const words = phrase.split(" ");
  const rows: string[][] = [];
  for (let i = 0; i < words.length; i += 2) rows.push(words.slice(i, i + 2));
  return (
    <View accessibilityLabel="Recovery phrase">
      {rows.map((row, r) => (
        <View key={r} style={{ flexDirection: "row", gap: SPACE[24] }}>
          {row.map((w, c) => (
            <View key={c} style={{ flex: 1, flexDirection: "row", gap: SPACE[8], alignItems: "baseline", borderBottomColor: p.hairline, borderBottomWidth: 1, paddingVertical: 11 }}>
              <Text style={{ color: p["text-secondary"], fontFamily: MONO, fontSize: 12, width: 20 }}>{r * 2 + c + 1}</Text>
              <Text style={{ color: p.text, fontFamily: MONO, fontSize: 15 }}>{w}</Text>
            </View>
          ))}
        </View>
      ))}
    </View>
  );
}

/** An address in groups of four, five to a row. With `check`, the first and the last group are outlined to compare. */
export function AddressChunks({ address, check, testID }: { address: string; check?: boolean; testID?: string }) {
  const p = usePalette();
  const { prefix, groups } = chunkAddress(address, 4);
  const rows: string[][] = [];
  for (let i = 0; i < groups.length; i += 5) rows.push(groups.slice(i, i + 5));
  return (
    <View testID={testID} accessible accessibilityLabel={`Address ${address}`} style={{ gap: 6 }}>
      <Text style={{ color: p["text-secondary"], fontFamily: MONO, fontSize: 13 }}>{prefix}</Text>
      {rows.map((row, r) => (
        <View key={r} style={{ flexDirection: "row", gap: 6 }}>
          {row.map((g, c) => {
            const edge = check && r * 5 + c === 0 ? true : check && r * 5 + c === groups.length - 1;
            return (
              <View key={c} style={{ flex: 1, alignItems: "center", paddingVertical: 8, borderRadius: RADIUS.sm, borderWidth: 2, borderColor: edge ? p.text : "transparent", backgroundColor: p.selected }}>
                <Text style={{ color: p.text, fontFamily: MONO, fontSize: 14, fontWeight: edge ? "700" : "400" }}>{g}</Text>
              </View>
            );
          })}
        </View>
      ))}
    </View>
  );
}

/* ---------- loading ---------- */

export function Skeleton({ width = "100%", height = 16 }: { width?: number | `${number}%`; height?: number }) {
  const p = usePalette();
  const reduce = useReducedMotion();
  const v = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    if (reduce) return;
    const loop = Animated.loop(Animated.sequence([Animated.timing(v, { toValue: 1, duration: 900, easing: Easing.inOut(Easing.quad), useNativeDriver: true }), Animated.timing(v, { toValue: 0, duration: 900, easing: Easing.inOut(Easing.quad), useNativeDriver: true })]));
    loop.start();
    return () => loop.stop();
  }, [reduce, v]);
  return <Animated.View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={{ width, height, borderRadius: RADIUS.sm, backgroundColor: p.selected, opacity: reduce ? 0.7 : v.interpolate({ inputRange: [0, 1], outputRange: [0.45, 0.9] }) }} />;
}

/* ---------- steps ---------- */

/** Numbered steps of a flow: done, current and to come. */
export function Stepper({ steps, current, label }: { steps: readonly string[]; current: number; label: string }) {
  const p = usePalette();
  return (
    <View accessibilityRole="progressbar" accessibilityLabel={label} accessibilityValue={{ min: 1, max: steps.length, now: Math.min(current + 1, steps.length), text: `Step ${Math.min(current + 1, steps.length)} of ${steps.length}: ${steps[Math.min(current, steps.length - 1)]}` }} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
      {steps.map((s, i) => {
        const done = i < current;
        const on = i === current;
        return (
          <View key={s} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0, flexGrow: i < steps.length - 1 ? 1 : 0 }}>
            <View style={{ width: 26, height: 26, flexShrink: 0, borderRadius: 13, alignItems: "center", justifyContent: "center", backgroundColor: on ? p.text : "transparent", borderWidth: 1, borderColor: done ? p["proof-verified"] : on ? p.text : p["control-border"] }}>
              {done ? <Icon name="check" size={14} color={p["proof-verified"]} /> : <Text style={{ color: on ? p.bg : p["text-secondary"], fontSize: 13, fontWeight: "600" }}>{i + 1}</Text>}
            </View>
            {on ? <Text numberOfLines={1} style={{ color: p.text, fontSize: 14, fontWeight: "600", flexShrink: 0 }}>{s}</Text> : null}
            {i < steps.length - 1 ? <View style={{ height: 1, flex: 1, minWidth: 12, backgroundColor: p.hairline }} /> : null}
          </View>
        );
      })}
    </View>
  );
}
