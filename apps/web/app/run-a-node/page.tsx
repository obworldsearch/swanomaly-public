// How an operator runs a full node from the published files alone. The same instructions ship inside the node archive
// (tools/release/pack-node.sh). The page says whether the files are published by reading the release manifest, and never carries an address:
// the genesis hash and the first peers are a file of the release.
import type { Metadata } from "next";
import Link from "next/link";

import { Callout, Code, Page, PageHero, Section } from "@/components/blocks";
import { readBlocks, readTables, sceneBlocks } from "@/lib/chain";
import { loadRelease } from "@/lib/release";

export const metadata: Metadata = { title: "Run your own node", description: "What a Swanomaly full node needs, which files to download and how to start it." };
export const dynamic = "force-dynamic";

/** The kinds of release file a node needs (tools/release/publish.mjs). */
const NEEDED = ["node", "genesis", "node-data", "network"];

const START = `mkdir real-data && tar -xzf swanomaly-real-data-<label>.tar.gz -C real-data
./swanomaly-node genesis check swanomaly-genesis-mainnet.json --real-data-dir ./real-data
./swanomaly-node init --data-dir ./data --genesis swanomaly-genesis-mainnet.json
./swanomaly-node run --data-dir ./data --real-data-dir ./real-data \\
  --p2p /ip4/0.0.0.0/tcp/18600 --rpc 127.0.0.1:18545 \\
  --bootnode <first peer address> --bootnode <second peer address>`;

const STATUS = `curl -s -H 'content-type: application/json' \\
  -d '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' http://127.0.0.1:18545/`;

export default async function RunANode() {
  const [drawn, tables] = await Promise.all([readBlocks(), readTables()]);
  const release = await loadRelease();
  const published = NEEDED.every((kind) => release?.files.some((f) => f.kind === kind));
  return (
    <Page>
      <PageHero
        title="Run your own node"
        lead="A full node believes nobody. It runs the winning attempt and every paid share of each block again, and computes the lesson of the models."
        scene={drawn?.length ? { kind: "chain", blocks: sceneBlocks(drawn, tables) } : { kind: "bell" }}
        sceneKey={`chain-${drawn?.[0]?.height ?? 0}`}
        hint={drawn?.length ? `The latest ${drawn.length} blocks of the mainnet. Point at one to read it.` : undefined}
      />

      <Section id="why" title="Node or miner?">
        <p>
          Mining does none of these checks. The miner can also start a node like this one beside itself, with the <code>--local-node</code> option, so that you check the chain you mine on.
        </p>
      </Section>

      <Section id="status" title="Are the files published?">
        {published ? (
          <Callout tone="info">
            <p>
              Yes. The node, the genesis file, the data files and the network file are on the <Link href="/download">download page</Link>.
            </p>
          </Callout>
        ) : (
          <Callout tone="note">
            <p>
              Not yet. A node needs four files: the node archive, the genesis file, the data files and the network file. They appear on the{" "}
              <Link href="/download">download page</Link> when a signed release carries all of them. The steps below are for that release.
            </p>
          </Callout>
        )}
      </Section>

      <Section id="computer" title="What the computer needs">
        <ul>
          <li>Linux on a 64-bit x86 processor, with glibc 2.38 or later and libstdc++. Ubuntu 24.04 and Debian 13 are recent enough; Ubuntu 22.04 and Debian 12 are not.</li>
          <li>A correct clock (NTP) and an internet connection.</li>
          <li>No graphics card. No Windows or macOS node is published.</li>
          <li>
            The commands below also use <code>minisign</code> and <code>curl</code>, which a fresh system may not have.
          </li>
        </ul>
      </Section>

      <Section id="files" title="Four files and their checksums">
        <ul>
          <li>
            <code>swanomaly-node-&lt;version&gt;-linux-x86_64.tar.gz</code>: the node.
          </li>
          <li>
            <code>swanomaly-genesis-mainnet.json</code>: the genesis file of the network.
          </li>
          <li>
            <code>swanomaly-real-data-&lt;label&gt;.tar.gz</code>: the data files the models learn from, one per model of the network, with their credits.
          </li>
          <li>
            <code>swanomaly-network-mainnet.txt</code>: the genesis hash and the addresses of the first peers.
          </li>
        </ul>
        <p>
          Check each file against <code>SHA256SUMS</code> and its signature before you use it, as the <Link href="/download#check">download page</Link> explains.
        </p>
      </Section>

      <Section id="start" title="Check, initialise, run">
        <Code label="Shell" copyLabel="the node commands">
          {START}
        </Code>
        <p>
          The genesis hash printed by the check must be the one in the network file. Give <code>--real-data-dir</code> and <code>--bootnode</code> at every start: the node
          keeps no list of peers, and it stops without its data files. Opening TCP port 18600 lets other nodes reach you. Keep the RPC port on 127.0.0.1, and never share
          the data folder, which holds the node&rsquo;s identity and admin token.
        </p>
      </Section>

      <Section id="sync" title="Is it in step?">
        <Code label="Shell" copyLabel="the status command">
          {STATUS}
        </Code>
        <p>
          <code>peers</code> must be above 0, and <code>height</code> must reach the height the explorer shows. To mine on your own node, add <code>--grpc 127.0.0.1:18546</code>{" "}
          to the run command, give the miner <code>--node http://127.0.0.1:18546</code>, and start it only once the node is in step. The rest of the miner command is on the{" "}
          <Link href="/mine">mining guide</Link>.
        </p>
        <p>
          Just after it starts (at most 30 seconds) and while it is downloading blocks it missed, the node hands out no mining work; the miner retries by itself. A peer that
          only claims to be ahead does not stop your miner. <code>--mine-while-behind</code> turns this off.
        </p>
      </Section>
    </Page>
  );
}
