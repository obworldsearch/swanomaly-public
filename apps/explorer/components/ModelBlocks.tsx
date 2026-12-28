"use client";
// The latest blocks of one simulation: each gave a lesson to its model.
import { useCallback } from "react";

import type { ChainPack } from "@/lib/pack";
import type { Registry } from "@/lib/view";

import { BlocksTable } from "./BlocksTable";

export function ModelBlocks({ pack, registry, table }: { pack: ChainPack; registry: Registry; table: number }) {
  return <BlocksTable pack={pack} registry={registry} only={useCallback((b: { table_id: number }) => b.table_id === table, [table])} per={8} most={40} hide={["sim", "tx", "bits"]} caption="Latest blocks that taught this model" />;
}
