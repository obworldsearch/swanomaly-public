"use client";
// The frame around the wallet: the one canvas of the 3D scenes, and the panel a visitor sees before the wallet is open. The
// scenes draw no balance and no key: they are pictures.
import type { ReactNode } from "react";

import { Stage, StageRoot } from "@swanomaly/ui/stage";

export function Frame({ children }: { children: ReactNode }) {
  return <StageRoot>{children}</StageRoot>;
}

/** Two linked rings, one for each key that signs a payment. It steps aside once the wallet is open. */
export function Gate({ children }: { children: ReactNode }) {
  return (
    <Stage className="w-gate__stage" scene={{ kind: "seal", centre: true }} sceneKey="gate">
      {children}
    </Stage>
  );
}
