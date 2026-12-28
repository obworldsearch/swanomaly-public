"use client";
// The scene of one block: a cube of glass with its simulation inside, its paid shares in orbit (white: the winner's), its neighbours.
import type { ReactNode } from "react";

import { type SceneBlock, type SimKind, Stage } from "@swanomaly/ui/stage";

export function BlockScene({ height, sim, group, mine, near, hint, children }: { height: number; sim: SimKind | null; group: string; mine: boolean[]; near: SceneBlock[]; hint: string; children: ReactNode }) {
  return (
    <Stage scene={{ kind: "block", h: height, sim, group, mine, near }} sceneKey={`block-${height}-${near.length}`} hint={hint}>
      {children}
    </Stage>
  );
}
