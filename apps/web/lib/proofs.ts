// The stages of "Watch a proof replayed" (how-it-works): which stage a replay is at, how long each stage lasts, how the
// three illustrated nodes progress inside the replay stage. Pure, so the tests can check it; the component only draws it.
// The data are recorded blocks (lib/recorded.ts). The nodes are an illustration of what every full node does: this page
// never runs the simulator and never claims a result it did not measure.

export interface Stage {
  id: "attempt" | "nonce" | "replay" | "compare" | "verified";
  title: string;
  /** What this stage shows, in a sentence. */
  text: string;
}

export const STAGES: readonly Stage[] = [
  { id: "attempt", title: "An attempt wins", text: "For this block the protocol drew one table. A miner ran its simulator on the block template and a nonce, and the event was rare enough." },
  { id: "nonce", title: "The nonce is public", text: "The block header carries the nonce of the winning attempt and its trace digest, in the clear." },
  { id: "replay", title: "Independent nodes replay it", text: "Each full node runs the same table on the same nonce, by itself, without trusting the miner." },
  { id: "compare", title: "Each node compares", text: "A node accepts the block only if the trace digest it obtains equals the one in the header." },
  { id: "verified", title: "Verified", text: "Every node got the same digest, so the block is accepted." },
];

export const LAST_STAGE = STAGES.length - 1;

/** How long each stage stays on screen while a replay plays by itself, in ms. */
export const STAGE_MS: readonly number[] = [1500, 1700, 2400, 1700, 0];

/** The stage after `stage`, held at the last one. `-1` means nothing is shown yet. */
export const nextStage = (stage: number): number => Math.min(LAST_STAGE, stage + 1);

/** The stage before `stage`, held at the first one. */
export const prevStage = (stage: number): number => Math.max(0, stage - 1);

/** Progress of a node's replay in [0, 1] while the replay stage is playing: the three nodes finish one after the other. */
export function nodeProgress(node: number, elapsedMs: number, totalMs = STAGE_MS[2]!): number {
  const start = node * 0.12;
  const span = 0.7;
  const p = (elapsedMs / totalMs - start) / span;
  return Math.min(1, Math.max(0, p));
}

export const NODE_NAMES = ["Node A", "Node B", "Node C"] as const;

/** The state of a stage given the current one: done before it, active at it, todo after it. */
export function stageState(index: number, current: number): "done" | "active" | "todo" {
  return index < current ? "done" : index === current ? "active" : "todo";
}

export function truncate(value: string, head = 8, tail = 8): string {
  return value.length > head + tail + 1 ? `${value.slice(0, head)}\u2026${value.slice(-tail)}` : value;
}
