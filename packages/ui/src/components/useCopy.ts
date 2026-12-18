"use client";
import { useCallback, useEffect, useReducer, useRef } from "react";
import { COPY_RESET_MS, copyReducer, copyText, type CopyState } from "./copy.ts";

/** Last resort for pages without the async Clipboard API (for example over plain HTTP). */
function legacyCopy(text: string): boolean {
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

export function useCopy(text: string, resetMs: number = COPY_RESET_MS, initial: CopyState = "idle"): { state: CopyState; copy: () => Promise<void> } {
  const [state, dispatch] = useReducer(copyReducer, initial);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = useCallback(async () => {
    const clipboard = typeof navigator === "undefined" ? undefined : navigator.clipboard;
    let result = await copyText(text, clipboard);
    if (result === "failed" && !clipboard && typeof document !== "undefined" && legacyCopy(text)) result = "copied";
    dispatch(result === "copied" ? "success" : "error");
    clearTimeout(timer.current);
    timer.current = setTimeout(() => dispatch("reset"), resetMs);
  }, [text, resetMs]);
  return { state, copy };
}
