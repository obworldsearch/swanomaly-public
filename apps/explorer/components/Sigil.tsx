"use client";
// The family sigils of the brand (brand/sigils), without their ring, and the chip that names a simulation with its sigil.
import Link from "next/link";
import type { ReactNode } from "react";

import type { SimInfo } from "@swanomaly/ui/stage/sims";

const MARKS: Record<string, ReactNode> = {
  atm: (
    <g transform="translate(12 12) scale(0.66) translate(-12 -12)" fill="none" stroke="currentColor" strokeWidth="1.97" strokeLinecap="round" strokeLinejoin="round"><path d="M6.6 17.5H17.4A3.6 3.6 0 0 0 17.8 10.3A5.6 5.6 0 0 0 7.2 10.7A3.45 3.45 0 0 0 6.6 17.5Z"/></g>
  ),
  spa: (
    <g transform="translate(12 12) scale(0.66) translate(-12 -12)" fill="none" stroke="currentColor" strokeWidth="1.97" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="5"/><path d="M21.74 8.07L21.8 8.29L21.83 8.54L21.81 8.79L21.75 9.06L21.65 9.35L21.51 9.64L21.33 9.95L21.11 10.26L20.84 10.58L20.54 10.91L20.21 11.24L19.84 11.58L19.43 11.92L19 12.25L18.53 12.59L18.04 12.92L17.52 13.25L16.97 13.58L16.41 13.9L15.82 14.21L15.22 14.51L14.61 14.8L13.98 15.07L13.35 15.34L12.71 15.59L12.07 15.82L11.42 16.04L10.78 16.24L10.15 16.43L9.52 16.59L8.9 16.73L8.3 16.86L7.71 16.96L7.14 17.04L6.59 17.1L6.07 17.14L5.57 17.16L5.1 17.15L4.65 17.12L4.24 17.08L3.87 17L3.52 16.91L3.21 16.8L2.95 16.66L2.71 16.51L2.52 16.34L2.37 16.14L2.26 15.93M2.26 15.93L2.2 15.71L2.17 15.46L2.19 15.21L2.25 14.94L2.35 14.65L2.49 14.36L2.67 14.05L2.89 13.74L3.16 13.42L3.46 13.09L3.79 12.76L4.16 12.42L4.57 12.08L5 11.75M16.86 6.96L17.41 6.9L17.93 6.86L18.43 6.84L18.9 6.85L19.35 6.88L19.76 6.92L20.13 7L20.48 7.09L20.79 7.2L21.05 7.34L21.29 7.49L21.48 7.66L21.63 7.86L21.74 8.07"/></g>
  ),
  swx: (
    <g transform="translate(12 12) scale(0.66) translate(-12 -12)" fill="none" stroke="currentColor" strokeWidth="1.97" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="3.9"/><path d="M18.6 12L21.4 12M16.67 16.67L18.65 18.65M12 18.6L12 21.4M7.33 16.67L5.35 18.65M5.4 12L2.6 12M7.33 7.33L5.35 5.35M12 5.4L12 2.6M16.67 7.33L18.65 5.35"/></g>
  ),
  fin: (
    <g transform="translate(12 12) scale(0.66) translate(-12 -12)" fill="none" stroke="currentColor" strokeWidth="1.97" strokeLinecap="round" strokeLinejoin="round"><rect x="4.4" y="13" width="3.8" height="7" rx="0.4" fill="currentColor" stroke="none"/><rect x="10.1" y="9" width="3.8" height="11" rx="0.4" fill="currentColor" stroke="none"/><rect x="15.8" y="5" width="3.8" height="15" rx="0.4" fill="currentColor" stroke="none"/></g>
  ),
  phy: (
    <g transform="translate(12 12) scale(0.66) translate(-12 -12)" fill="none" stroke="currentColor" strokeWidth="1.97" strokeLinecap="round" strokeLinejoin="round"><path d="M6.5 3.5H17.5M12 3.5L15.6 15.3"/><circle cx="16.3" cy="17.6" r="2.6" fill="currentColor" stroke="none"/><circle cx="7.7" cy="17.6" r="2.4"/><path d="M9.4 18.9A14.2 14.2 0 0 0 14.1 18.9" strokeDasharray="1 1.2"/></g>
  ),
};

export function SimChip({ sim, full = false, href }: { sim: Pick<SimInfo, "name" | "short" | "group" | "sigil">; full?: boolean; href?: string }) {
  const mark = MARKS[sim.sigil];
  const inside = (
    <>
      {mark ? (
        <svg viewBox="0 0 24 24" aria-hidden="true">
          {mark}
        </svg>
      ) : (
        <i aria-hidden="true" />
      )}
      <span>{full ? sim.name : sim.short}</span>
    </>
  );
  return href ? (
    <Link href={href} className={`v-chip g-${sim.group}`}>
      {inside}
    </Link>
  ) : (
    <span className={`v-chip g-${sim.group}`}>{inside}</span>
  );
}
