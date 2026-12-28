// The block-found celebration (premium direction, signature moment 6): when it fires, what it shows, and the user's
// preferences. A light sweep with the block's details; no sound unless the user turns it on; no motion with reduced motion.
import type { MinerStatus } from "./commands.ts";

export interface BlockEvent {
  height: number;
  hash: string;
  tableId: number;
  /** Unix seconds, when the miner knows it. */
  unix: number | null;
  /** How many blocks this session has found, this one included. */
  count: number;
  /** Told in one line that closes by itself, not with the full card: blocks are coming quickly. */
  quiet?: boolean;
}

/**
 * The new block, when the miner's count went up since `previous` and its details are known. `previous` is `null` for the first
 * reading, which only sets the baseline: blocks found before the screen opened are not celebrated again.
 */
export function detectBlock(previous: number | null, m: Pick<MinerStatus, "blocks" | "last_block_height" | "last_block_hash" | "last_block_table" | "last_block_unix">): BlockEvent | null {
  if (previous === null || m.blocks <= previous) return null;
  if (m.last_block_height === null || !m.last_block_hash || m.last_block_table === null) return null;
  return { height: m.last_block_height, hash: m.last_block_hash, tableId: m.last_block_table, unix: m.last_block_unix, count: m.blocks };
}

/** The full card covers the window, so it is not put up again for this long after the last one: the blocks in between get one line. */
export const CARD_EVERY_MS = 10 * 60_000;

/** Whether a new block gets the full card. A card still open is refreshed; after it, the next one waits for `CARD_EVERY_MS`. */
export function fullCard(cardOpen: boolean, lastCardAt: number | null, now: number): boolean {
  return cardOpen || lastCardAt === null || now - lastCardAt >= CARD_EVERY_MS;
}

export interface Prefs {
  /** The light sweep when a block is found. */
  celebrate: boolean;
  /** A soft two-note chime with it. Off by default. */
  chime: boolean;
  /** The 3D scenes move. When off, they hold still. */
  scenes: boolean;
}

export const DEFAULT_PREFS: Prefs = { celebrate: true, chime: false, scenes: true };
export const PREFS_KEY = "swanomaly.desktop.prefs";

/** Reads stored preferences; anything unreadable falls back to the defaults, key by key. */
export function parsePrefs(raw: string | null): Prefs {
  try {
    const v = raw ? (JSON.parse(raw) as Partial<Prefs>) : {};
    const read = (k: keyof Prefs) => (typeof v[k] === "boolean" ? v[k] : DEFAULT_PREFS[k]);
    return { celebrate: read("celebrate"), chime: read("chime"), scenes: read("scenes") };
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

/**
 * Pictures a second of the 3D scenes. The graphics card belongs to the miner: few pictures while it mines, none new when the window is not the
 * one in use, and none at all when the person turned the movement off.
 */
export function scenePace(p: Pick<Prefs, "scenes">, mining: boolean, focused: boolean): number {
  if (!p.scenes || !focused) return 0;
  return mining ? 20 : 40;
}

/** What actually plays: reduced motion switches the sweep off; the chime is its own choice and never plays by default. */
export function effects(p: Pick<Prefs, "celebrate" | "chime">, reducedMotion: boolean): { sweep: boolean; chime: boolean } {
  return { sweep: p.celebrate && !reducedMotion, chime: p.celebrate && p.chime };
}
