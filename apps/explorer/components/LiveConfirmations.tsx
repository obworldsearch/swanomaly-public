"use client";
// Confirmations of a block, kept current from the live tip: the server prints the count it read, the browser raises it as
// new blocks arrive (never lowers it: a missing tip means "no news", not "fewer").
import { figure } from "@/lib/format";

import { useChain } from "./ChainProvider";

export function LiveConfirmations({ height, initial }: { height: number; initial: number }) {
  const { tip } = useChain();
  const live = tip === null ? 0 : Math.max(0, tip - height + 1);
  const n = Math.max(initial, live);
  return (
    <span className="t-num">
      {figure(n)} {n === 1 ? "confirmation" : "confirmations"}
    </span>
  );
}
