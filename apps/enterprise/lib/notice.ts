// The notice a form action leaves for the next page (review 2026-12-19, E-3).
//
// It used to travel in the address (`?done=...`, `?error=...`) and the page printed it, so a link someone else made could put any sentence on the
// portal in the portal's own voice. It now travels in a short-lived cookie that only the server sets, from the action that just ran: an address can
// no longer carry a notice.

export type Notice = { kind: "done" | "error"; text: string };

/** The cookie that carries the notice. */
export const NOTICE_COOKIE = "swanomaly_notice";
/** Seconds the notice lives: long enough to follow the redirect, short enough not to come back later. */
export const NOTICE_SECONDS = 15;
const MAX_TEXT = 400;

export function encodeNotice(kind: Notice["kind"], text: string): string {
  return encodeURIComponent(JSON.stringify({ kind, text: text.slice(0, MAX_TEXT) }));
}

/** The notice in a cookie value, or null when it is missing or is not exactly what [`encodeNotice`] writes. */
export function decodeNotice(raw: string | undefined): Notice | null {
  if (!raw) return null;
  try {
    const v: unknown = JSON.parse(decodeURIComponent(raw));
    if (typeof v !== "object" || v === null) return null;
    const { kind, text } = v as Record<string, unknown>;
    if ((kind !== "done" && kind !== "error") || typeof text !== "string" || text.length === 0 || text.length > MAX_TEXT) return null;
    return { kind, text };
  } catch {
    return null;
  }
}
