"use client";
// The chain as one object you can turn, with the list of the same blocks under it: a simulation picked above lights up its blocks in both.
import { useRouter } from "next/navigation";
import { type ReactNode, useCallback, useMemo, useState } from "react";

import { Stage } from "@swanomaly/ui/stage";

import { type ChainPack, grow, perTable, tipOf } from "@/lib/pack";
import { count, type Registry, sceneBlocks, simIn } from "@/lib/view";

import { BlocksTable } from "./BlocksTable";
import { useChain } from "./ChainProvider";
import { More } from "./ui";

export function ChainView({ pack: first, registry, order, children }: { pack: ChainPack; registry: Registry; /** Table ids in the order of the buttons. */ order: readonly number[]; children: ReactNode }) {
  const { blocks } = useChain();
  const router = useRouter();
  const pack = useMemo(() => grow(first, blocks), [first, blocks]);
  const [only, setOnly] = useState(0);
  const [bad, setBad] = useState(false);
  const scene = useMemo(() => sceneBlocks(pack, registry), [pack, registry]);
  const had = useMemo(() => perTable(pack), [pack]);
  const pick = useCallback((b: { table_id: number }) => b.table_id === only, [only]);
  const tip = tipOf(pack);
  const ids = [...order, ...[...had.keys()].filter((id) => !order.includes(id))].filter((id) => had.has(id));
  return (
    <>
      <Stage
        scene={{ kind: "chain", blocks: scene, only }}
        sceneKey={`chain-${scene[0]?.h}-${tip}-${only}`}
        zoom
        hint={`Length: shares paid. Colour: field of the simulation. Orange: the latest block.${scene.length < pack.id.length || pack.from > 0 ? ` The latest ${count(scene.length)} blocks are drawn.` : ""}`}
      >
        <h1 className="v-h1 is-md">Every block since genesis.</h1>
        <p className="v-lede">Turn the chain, point at a block, open it. Pick a simulation to light up its blocks only.</p>
        <div className="v-filt v-gap-s" role="group" aria-label="Show one simulation">
          <button type="button" aria-pressed={only === 0} onClick={() => setOnly(0)}>
            All
          </button>
          {ids.map((id) => (
            <button key={id} type="button" aria-pressed={only === id} onClick={() => setOnly(only === id ? 0 : id)}>
              {simIn(registry, id).short}
            </button>
          ))}
        </div>
      </Stage>
      {children}
      <section className="v-sec is-tight" aria-labelledby="all">
        <div className="v-hd">
          <h2 className="v-h2" id="all">
            {only ? `Blocks of ${simIn(registry, only).name.toLowerCase()}` : "All blocks"}
          </h2>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const v = String(new FormData(e.currentTarget).get("height") ?? "").replace(/[\s,]/g, "");
              const ok = /^\d+$/.test(v) && Number(v) <= tip;
              setBad(!ok);
              if (ok) router.push(`/block/${Number(v)}`);
            }}
          >
            <input className="v-field" name="height" inputMode="numeric" placeholder={`Go to a height, 0 to ${tip}`} aria-label="Go to a block height" aria-invalid={bad} aria-describedby={bad ? "height-bad" : undefined} />
            {bad ? (
              <p className="v-small v-dim" id="height-bad" role="alert">
                Give a height from 0 to {count(tip)}.
              </p>
            ) : null}
          </form>
        </div>
        <BlocksTable pack={pack} registry={registry} {...(only ? { only: pick } : {})} />
        {pack.from > 0 ? (
          <p className="v-gap-s">
            <More href={`/blocks?before=${pack.from}`}>Older blocks</More>
          </p>
        ) : null}
      </section>
    </>
  );
}
