"use client";
// The models as they are now: their real weights as a flower of links, and around it the exam under way, one mark per block.
import type { ReactNode } from "react";

import { Stage } from "@swanomaly/ui/stage";

import { type ModelLite, sceneModels } from "@/lib/scene-data";

export function AiStage({ models, done, window, hint, children }: { models: ModelLite[]; done: number; window: number; hint: string; children: ReactNode }) {
  return (
    <Stage scene={models.length ? { kind: "brain", models: sceneModels(models), done, window } : { kind: "haze" }} sceneKey={`ai-${models.map((m) => m.lessons).join(".")}-${done}`} hint={hint}>
      {children}
    </Stage>
  );
}
