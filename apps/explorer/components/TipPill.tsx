"use client";
// The header's live pill: the newest block and how fresh the connection is.
import Link from "next/link";

import { LiveIndicator } from "@swanomaly/ui/components";

import { figure } from "@/lib/format";

import { useChain } from "./ChainProvider";

export function TipPill({ waiting: notStarted }: { waiting: boolean }) {
  const { tip, link } = useChain();
  // With no block before the mainnet works there is no tip to show: the banner says why, and the header keeps its room.
  if (tip === null && notStarted) return null;
  const state = link === "offline" ? "offline" : tip === null ? "connecting" : "live";
  const text = tip === null ? (link === "offline" ? "Offline" : "Connecting") : `Block ${figure(tip)}`;
  return (
    <Link href={tip === null ? "/blocks" : `/block/${tip}`} className="ex-tip" aria-label={tip === null ? `Chain tip: ${text}` : `Latest block ${figure(tip)}, ${link === "live" ? "live" : link === "offline" ? "offline, last known" : "updating"}`}>
      <LiveIndicator state={state} label={<span className="ex-tip-n">{tip === null ? text : <><span className="ex-tip-w">Block </span>{figure(tip)}</>}</span>} />
    </Link>
  );
}
