// The still picture of the constellation: the same layout rule as the WebGL one (angle by science group, radius by order
// of blocks, size by rarity), as plain numbers in a 0 to 100 box. It is drawn on the server, so the card has its picture
// before any script runs, and the WebGL scene replaces it when it is ready.
import { GROUP_NAMES } from "@swanomaly/ui";

import { familyOfTable } from "./activity.ts";

export interface StillStar {
  x: number;
  y: number;
  r: number;
  /** 0 to 1. */
  o: number;
  group: string;
}

const GROUPS = Object.keys(GROUP_NAMES);

export function stillStars(blocks: readonly { height: number; table_id: number; rarity_bits: string }[]): StillStar[] {
  if (blocks.length === 0) return [];
  const heights = blocks.map((b) => b.height);
  const h0 = Math.min(...heights);
  const h1 = Math.max(...heights);
  const bits = blocks.map((b) => Number.parseFloat(b.rarity_bits) || 0);
  const b0 = Math.min(...bits);
  const b1 = Math.max(...bits);
  return blocks.map((b, i) => {
    const group = familyOfTable(b.table_id)?.group ?? "science";
    const g = Math.max(0, GROUPS.indexOf(group));
    const within = ((b.height * 0.6180339887) % 1) * 0.8 + 0.1;
    const angle = ((g + within) / GROUPS.length) * Math.PI * 2;
    const radius = 0.12 + 0.86 * (h1 > h0 ? (b.height - h0) / (h1 - h0) : 1);
    const k = b1 > b0 ? (bits[i]! - b0) / (b1 - b0) : 0.6;
    return {
      x: Math.round((50 + Math.cos(angle) * radius * 46) * 100) / 100,
      y: Math.round((50 + Math.sin(angle) * radius * 46) * 100) / 100,
      r: Math.round((0.5 + 0.9 * k) * 100) / 100,
      o: Math.round((0.45 + 0.55 * k) * 100) / 100,
      group,
    };
  });
}
