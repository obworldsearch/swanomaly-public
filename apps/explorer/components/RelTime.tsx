"use client";
// Relative time computed in the browser after mount: the server renders the UTC time, so the server's clock never leaks into
// the HTML (no hydration mismatch, stable screenshots).
import { useNow } from "@/lib/now";
import { ago, clock, utc } from "@/lib/time";

export function RelTime({ timestamp, long = false }: { timestamp: number; long?: boolean }) {
  const now = useNow(5_000);
  return (
    <time dateTime={new Date(timestamp * 1000).toISOString()} title={utc(timestamp)}>
      {now === null ? (long ? utc(timestamp) : `${clock(timestamp)} UTC`) : ago(timestamp, now)}
    </time>
  );
}
