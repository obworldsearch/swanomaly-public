// Search (§17.2): a height, a hash (block or transaction), an address or a table code. This page is what the search field
// reaches without script and what the palette falls back to; with script, Ctrl/Cmd + K opens the palette instead.
import type { Metadata } from "next";
import { redirect } from "next/navigation";

import { EmptyState, Input } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { api } from "@/lib/api";
import { classify } from "@/lib/format";

export const metadata: Metadata = { title: "Search" };
export const dynamic = "force-dynamic";

export default async function Search({ searchParams }: { searchParams: Promise<{ q?: string }> }) {
  const q = (await searchParams).q ?? "";
  const kind = classify(q);
  const client = api();
  switch (kind.kind) {
    case "height":
      redirect(`/block/${kind.value}`);
    case "address":
      redirect(`/address/${kind.value}`);
    case "table":
      redirect(`/tables/${kind.value}`);
    case "hash": {
      const block = await client.block(kind.value).then(() => true).catch(() => false);
      redirect(block ? `/block/${kind.value}` : `/tx/${kind.value}`);
    }
    default:
      return (
        <div className="ex-main ex-stack">
          <div>
            <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Search" }]} />
            <header className="ex-pagehead">
              <div>
                <h1 className="t-headline">Search</h1>
                <p className="t-lead">Type a block height, a block or transaction hash, an address or a table code.</p>
              </div>
            </header>
          </div>
          <form action="/search" role="search" className="ex-searchform">
            <Input name="q" label="Search the chain" defaultValue={q} placeholder="Height, hash, address or table code" startIcon="search" size="lg" autoComplete="off" spellCheck={false} className="ex-searchform__input" />
            <button type="submit" className="swn-btn" data-variant="primary" data-size="lg">
              <span className="swn-btn__label">Search</span>
            </button>
          </form>
          {q ? (
            <EmptyState title="Nothing matches that search" icon="search" headingLevel={2}>
              A height is a whole number, a hash has 64 hexadecimal characters, an address starts with its network prefix, and a table code looks like ATM-03.
            </EmptyState>
          ) : (
            <p className="card-note">Shortcut: press Ctrl or Cmd + K on any page to search without leaving it.</p>
          )}
        </div>
      );
  }
}
