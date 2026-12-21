"use client";
// The wallet's screens live in the URL hash (#/send, #/activity/<id>), so the browser's back button works and the keys never
// leave memory: nothing secret is in the hash.
import { useCallback, useSyncExternalStore } from "react";

export type View = "home" | "send" | "receive" | "activity" | "hybrid" | "settings";
export interface Route {
  view: View;
  /** A transaction id on the activity detail. */
  id: string | null;
}

const VIEWS: readonly View[] = ["home", "send", "receive", "activity", "hybrid", "settings"];

export function parseRoute(hash: string): Route {
  const [, view, id] = /^#\/([a-z]+)(?:\/([0-9a-f]{64}))?$/.exec(hash) ?? [];
  return { view: VIEWS.find((v) => v === view) ?? "home", id: view === "activity" && id ? id : null };
}

export const hrefOf = (view: View, id?: string) => (view === "home" ? "#/" : `#/${view}${id ? `/${id}` : ""}`);

const subscribe = (l: () => void) => {
  window.addEventListener("hashchange", l);
  return () => window.removeEventListener("hashchange", l);
};

export function useRoute(): { route: Route; go: (view: View, id?: string) => void } {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash, () => "");
  const go = useCallback((view: View, id?: string) => {
    window.location.hash = hrefOf(view, id);
  }, []);
  return { route: parseRoute(hash), go };
}
