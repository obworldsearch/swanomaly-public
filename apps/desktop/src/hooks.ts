// Small hooks shared by the screens: polling, reduced motion, online state and a clipboard helper.
import { useCallback, useEffect, useRef, useState } from "react";

import { message } from "./commands.ts";

/** Loads now, then every `everyMs`; keeps the last good data when a refresh fails. */
export function usePoll<T>(load: () => Promise<T>, everyMs: number | null) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [updated, setUpdated] = useState<number | null>(null);
  const reload = useCallback(() => {
    return load()
      .then((d) => {
        setData(d);
        setError(null);
        setUpdated(Date.now());
      })
      .catch((e: unknown) => setError(message(e)));
  }, [load]);
  useEffect(() => {
    void reload();
    if (!everyMs) return;
    const timer = window.setInterval(() => void reload(), everyMs);
    return () => window.clearInterval(timer);
  }, [reload, everyMs]);
  return { data, error, updated, reload };
}

/** `prefers-reduced-motion: reduce`, live. */
export function useReducedMotion(): boolean {
  const query = "(prefers-reduced-motion: reduce)";
  const [reduced, setReduced] = useState(() => typeof matchMedia !== "undefined" && matchMedia(query).matches);
  useEffect(() => {
    const mq = matchMedia(query);
    const on = () => setReduced(mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  return reduced;
}

/** Whether this window is the one in use, live. */
export function useFocused(): boolean {
  const [focused, setFocused] = useState(() => typeof document === "undefined" || document.hasFocus());
  useEffect(() => {
    const read = () => setFocused(document.hasFocus() && !document.hidden);
    window.addEventListener("focus", read);
    window.addEventListener("blur", read);
    document.addEventListener("visibilitychange", read);
    return () => {
      window.removeEventListener("focus", read);
      window.removeEventListener("blur", read);
      document.removeEventListener("visibilitychange", read);
    };
  }, []);
  return focused;
}

/** `navigator.onLine`, live. */
export function useOnline(): boolean {
  const [online, setOnline] = useState(() => (typeof navigator === "undefined" ? true : navigator.onLine));
  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    window.addEventListener("online", up);
    window.addEventListener("offline", down);
    return () => {
      window.removeEventListener("online", up);
      window.removeEventListener("offline", down);
    };
  }, []);
  return online;
}

/** Copies text; resolves to whether it worked. */
export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    try {
      return document.execCommand("copy");
    } catch {
      return false;
    } finally {
      area.remove();
    }
  }
}

/** A counter that goes up each time `value` goes up (not on the first reading): it keys an animation that should play once per real step. */
export function usePulse(value: number | null): number {
  const previous = useRef<number | null>(null);
  const [pulses, setPulses] = useState(0);
  useEffect(() => {
    if (value !== null && previous.current !== null && value > previous.current) setPulses((n) => n + 1);
    previous.current = value;
  }, [value]);
  return pulses;
}
