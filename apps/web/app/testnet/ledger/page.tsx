// Testnet program ledger: one line per testnet address, so that anyone can check their own. The data is lib/testnet-ledger.ts.
import type { Metadata } from "next";
import Link from "next/link";

import { Code, Page, PageHero, Section } from "@/components/blocks";
import { TESTNET_FINAL } from "@/lib/site";
import { coins, ledgerLines } from "@/lib/testnet-ledger";

export const metadata: Metadata = {
  title: "Testnet ledger",
  description: "What each address earned on the closed Swanomaly testnet, line by line, with the list first frozen beside it.",
};
export const dynamic = "force-dynamic";

export default function TestnetLedger() {
  const lines = ledgerLines();
  return (
    <Page>
      <PageHero
        eyebrow="Testnet program"
        title="The testnet ledger, line by line"
        lead={`${TESTNET_FINAL.addresses} addresses, up to block ${TESTNET_FINAL.block.toLocaleString("en-US")}. Find your testnet address to check your line.`}
        seed={3}
      />

      <Section id="lines" eyebrow="The list" title="Every address">
        <p>
          The first column is the list first frozen, the second the list the program pays from. No address has less in the second. A line is paid only when
          its address is <Link href="/testnet#link">linked</Link> to a mainnet address before the deadline. Addresses of the founder, the team and the project are
          excluded.
        </p>
        <div className="table-scroll" tabIndex={0} role="region" aria-label="Testnet ledger">
          <table className="ledger ledger-stack text-14">
            <thead>
              <tr>
                <th scope="col">Testnet address</th>
                <th scope="col">
                  <span className="normal-case">tSWNM</span>, first frozen
                </th>
                <th scope="col">
                  <span className="normal-case">tSWNM</span>, counted
                </th>
                <th scope="col">SWNM if linked</th>
              </tr>
            </thead>
            <tbody>
              {lines.map((l) => (
                <tr key={l.address}>
                  <td>
                    <code>{l.address}</code>
                  </td>
                  <td data-label="tSWNM, first frozen">{coins(l.firstCygnets)}</td>
                  <td data-label="tSWNM, counted">{coins(l.cygnets)}</td>
                  <td data-label="SWNM if linked">{l.excluded ? "excluded" : coins(l.payout)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>

      <Section id="files" eyebrow="The files" title="The two lists and their Merkle roots">
        <p>
          <a href="/testnet/ledger-6138.csv">The list the program pays from (CSV)</a>. Its Merkle root:
        </p>
        <Code label="Merkle root of the list" copyLabel="the Merkle root" wrap>
          {TESTNET_FINAL.merkleRoot}
        </Code>
        <p>
          <a href="/testnet/ledger-6138-first.csv">The list first frozen (CSV)</a>, kept unchanged. Its Merkle root:
        </p>
        <Code label="Merkle root of the list first frozen" copyLabel="the first Merkle root" wrap>
          {TESTNET_FINAL.firstMerkleRoot}
        </Code>
      </Section>
    </Page>
  );
}
