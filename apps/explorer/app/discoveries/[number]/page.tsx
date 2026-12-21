// One confirmed discovery: its record, the four proofs, the block it came from, the real-data test, the founder's signature check and
// what it does not show. Only an entry of the verified ledger has a page; every other address is a missing page.
import type { Metadata } from "next";
import { notFound } from "next/navigation";

import "@swanomaly/ui/discovery.css";

import { entryNumber } from "@swanomaly/ui/discovery/ledger";

import { DiscoveryDetail } from "@/components/disc-detail";
import { readLedger } from "@/lib/disc";

export const dynamic = "force-dynamic";

async function find(params: Promise<{ number: string }>) {
  const n = entryNumber((await params).number);
  const verified = readLedger();
  const entry = n === null || !verified ? undefined : verified.ledger.entries.find((e) => e.number === n);
  return { verified, entry };
}

export async function generateMetadata({ params }: { params: Promise<{ number: string }> }): Promise<Metadata> {
  const { entry } = await find(params);
  // A missing record has the head of any missing page.
  return entry ? { title: `Discovery #${entry.number}`, description: entry.summary.slice(0, 200) } : {};
}

export default async function DiscoveryRecord({ params }: { params: Promise<{ number: string }> }) {
  const { verified, entry } = await find(params);
  if (!verified || !entry) notFound();
  return <DiscoveryDetail entry={entry} verified={verified} />;
}
