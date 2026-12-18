"use client";
// The canvas scene, loaded after the first paint by SceneLayer. It hands the chain's blocks to the
// engine (lib/engine.ts) and gives the hero back to the still image if the engine says so.
import { useEffect, useRef } from "react";

import { SceneEngine } from "@/lib/engine";
import { tablesByGroup } from "@/lib/scene";

import { useFeed } from "./ChainFeed";
import type { SceneTable } from "./SceneLayer";

export interface HeroCanvasProps {
  tables: SceneTable[];
  onStill: () => void;
}

export default function HeroCanvas({ tables, onStill }: HeroCanvasProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const feed = useFeed();
  const seed = useRef(feed.seed ?? []);
  const stillRef = useRef(onStill);
  stillRef.current = onStill;

  useEffect(() => {
    const el = canvas.current;
    const hero = el?.closest<HTMLElement>(".hero");
    const stage = hero?.querySelector<HTMLElement>("[data-stage]");
    if (!el || !hero || !stage) return;
    let engine: SceneEngine;
    try {
      engine = new SceneEngine({
        hero,
        stage,
        canvas: el,
        tables: tablesByGroup(tables),
        names: new Map(tables.map((t) => [t.id, `${t.code} ${t.name}`])),
        seed: seed.current.map((a) => ({ height: a.height, tableId: a.tableId, recorded: a.recorded })),
        onStill: () => {
          hero.dataset.scene = "still";
          stillRef.current();
        },
      });
    } catch {
      hero.dataset.scene = "still";
      stillRef.current();
      return;
    }
    const off = feed.subscribe((a) => engine.push({ height: a.height, tableId: a.tableId, recorded: a.recorded, restart: a.restart }));
    hero.dataset.scene = "live";
    engine.start();
    return () => {
      off();
      engine.destroy();
    };
    // The engine is created once per mount; the feed and the tables do not change while it runs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return <canvas ref={canvas} className="hero-canvas" />;
}
