// Explorer terminal: read-only commands and in-browser block checks (ADR 0106). `?run=verify 12` fills the command in
// (the block page's "Open in terminal" link); it does not run until the visitor presses Enter.
import type { Metadata } from "next";

import { PageHead } from "@/components/PageHead";
import { Terminal } from "@/components/Terminal";
import { publicApiBase } from "@/lib/api";

export const dynamic = "force-dynamic";
export const metadata: Metadata = { title: "Terminal" };

export default async function TerminalPage({ searchParams }: { searchParams: Promise<{ run?: string }> }) {
  const run = (await searchParams).run ?? "";
  // Only a plain command is prefilled: words, digits and spaces.
  const initial = /^[a-z0-9 ]{1,40}$/i.test(run) ? run : "";
  return (
    <>
      <PageHead
        crumbs={[{ label: "Overview", href: "/" }, { label: "Terminal" }]}
        title="Terminal"
        lede="Read only: no wallet, nothing is sent to the chain. The verify command re-computes block hashes, tickets, paid shares, share roots and the reward split in your browser."
      />
      <div className="v-sec is-tight v-in">
      <Terminal apiBase={publicApiBase()} initial={initial} />
      </div>
    </>
  );
}
