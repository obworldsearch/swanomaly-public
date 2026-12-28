// Public API (§17.2): the endpoints the explorer itself uses. Public chain data only: rarity is unitless bits,
// amounts are cygnets, and a winning attempt is public (nonce and trace digest in the header, an internal working paper).
import type { Metadata } from "next";
import Link from "next/link";

import { Callout, Code, Page, PageHero, Section } from "@/components/blocks";
import { companion } from "@/lib/site";

export const metadata: Metadata = { title: "Public API", description: "Read the Swanomaly chain from your own code: REST, read-only GraphQL and a live block stream." };

const ENDPOINTS: ReadonlyArray<readonly [string, string, string]> = [
  ["GET", "/v1/status", "Chain height and tip hash."],
  ["GET", "/v1/blocks", "Latest blocks. Parameters: limit, before."],
  ["GET", "/v1/blocks/{id}", "One block by height or hash, with its transactions and shares."],
  ["GET", "/v1/tx/{id}", "One transaction."],
  ["POST", "/v1/tx", "Broadcast a signed transaction."],
  ["GET", "/v1/address/{address}", "An account: balance, spendable amount, nonce, and its multisig policy if it has one."],
  ["GET", "/v1/address/{address}/txs", "Transactions of an address."],
  ["GET", "/v1/address/{address}/rewards", "Blocks won and shares paid to an address, with the amounts."],
  ["GET", "/v1/addresses", "Every address the chain has shown, with its balance. Parameters: offset, limit."],
  ["GET", "/v1/network", "Network statistics over the latest blocks: block time, difficulty, peers."],
  ["GET", "/v1/network/history", "Addresses seen over the life of the chain, and the newest ones."],
  ["GET", "/v1/tables", "The table registry: code, name, family, status, weight."],
  ["GET", "/v1/sponsorships", "Table sponsorships that are running."],
  ["GET", "/v1/ai", "The AI models: version, latest exam, and the constant guess to beat."],
  ["GET", "/v1/ai/history", "Every closed exam of every model."],
  ["GET", "/v1/ai/{table_id}/weights", "The weights of one model, as the chain stores them."],
  ["GET", "/v1/supply", "Supply figures: cap, created, burned, circulating."],
  ["GET", "/v1/supply/{figure}", "One figure alone, in SWNM, as plain text: circulating, total or max."],
  ["GET", "/v1/proofs", "Data to replay blocks: header, paid share leaves and the reward breakdown."],
  ["GET", "/v1/contribution", "Counts of the shares and candidates contributed to the project, when published."],
  ["POST", "/v1/graphql", "Read-only GraphQL over the same data."],
  ["GET", "/v1/stream", "WebSocket: every new block, and a message when the chain reorganises."],
  ["GET", "/v1/openapi.json", "The OpenAPI document of all of the above."],
];

export default function ApiPage() {
  const base = companion("api");
  return (
    <Page>
      <PageHero
        title="Read the chain from your own code"
        lead="REST, read-only GraphQL and a live stream of new blocks. No key, no account. It serves the public chain data the explorer shows, and nothing else."
      />

      <Section id="start" title="Two calls">
        <Code label="Chain height and tip">{`curl ${base}/v1/status`}</Code>
        <Code label="The five latest blocks">{`curl "${base}/v1/blocks?limit=5"`}</Code>
        <p className="text-14">
          The OpenAPI document, <code>{base}/v1/openapi.json</code>, describes every field and generates clients. This website’s own explorer uses the same
          TypeScript client.
        </p>
      </Section>
      <Section id="endpoints" title="Endpoints">
        <div className="table-scroll" tabIndex={0} role="region" aria-label="API endpoints">
          <table className="ledger text-14">
            <caption className="sr-only">Public API endpoints</caption>
            <thead>
              <tr>
                <th scope="col">Method</th>
                <th scope="col">Path</th>
                <th scope="col">What it returns</th>
              </tr>
            </thead>
            <tbody>
              {ENDPOINTS.map(([method, path, what]) => (
                <tr key={`${method}${path}`}>
                  <td className="font-mono text-12">{method}</td>
                  <td className="font-mono text-12">{path}</td>
                  <td className="whitespace-normal">{what}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>

      <Section id="units" title="Units and limits">
        <ul className="list-disc pl-24">
          <li>
            <strong>Amounts</strong> are in cygnets: 1 SWNM is 100,000,000 cygnets.
          </li>
          <li>
            <strong>Rarity</strong> is unitless bits: a rarity of k bits means about 1 in 2^k attempts.
          </li>
          <li>
            <strong>Timestamps</strong> are seconds since 1970, UTC.
          </li>
          <li>
            <strong>Fair use.</strong> The API applies a rate limit per IP address. Be kind: poll no faster than the block time, or use the stream. Scraping
            beyond the limits breaks the{" "}
            <Link href="/legal/terms" className="underline">
              terms of use
            </Link>
            .
          </li>
        </ul>
      </Section>

      <Section id="private" title="What the API does not do">
        <p>
          Winning attempts are public: a block header carries the nonce and the trace digest, so anyone can replay an attempt and check it. The API serves
          chain data, not conclusions. It never announces a discovery: the AI proposes, and only the founder confirms.
        </p>
      </Section>
    </Page>
  );
}
