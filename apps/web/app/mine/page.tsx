// Mining guide (§17.2): what mining is here, the steps for Windows, Linux and HiveOS (the first tab follows the visitor's
// system), CPU and GPU, measured speeds, pools, what is earned. Speeds are the ones measured on one machine
// (an internal working paper and the benchmark of 2026-12-10): stated with their limits. Network values come from lib/site.ts.
import type { Metadata } from "next";
import { headers } from "next/headers";
import Link from "next/link";

import { Icon } from "@swanomaly/ui/components";

import { ButtonLink, Callout, Cards, Card, Code, Facts, Page, PageHero, Section, StatusChip, Steps } from "@/components/blocks";
import { RewardDiagram } from "@/components/Diagrams";
import { OsTabs, type OsId } from "@/components/OsTabs";
import { BENCH, speedup } from "@/lib/bench";
import { loadRelease, platformOf } from "@/lib/release";
import { LAUNCH_TABLES, LINK_DEADLINE, MAINNET_LIVE, NETWORK, linkingOpen, minerCommand } from "@/lib/site";

export const metadata: Metadata = {
  title: "Mine",
  description: "Mine Swanomaly on Windows or Linux with your processor or an NVIDIA graphics card: how it works, measured speeds, pools, and the steps to start.",
};
export const dynamic = "force-dynamic";

const n = (x: number) => x.toLocaleString("en-US");
const name = (code: string) => LAUNCH_TABLES.find((t) => t.code === code)?.name ?? code;

function Bars({ cpu, gpu }: { cpu: number; gpu: number | null }) {
  const top = Math.max(cpu, gpu ?? 0);
  const w = (v: number) => Math.max(1.5, (v / top) * 100);
  return (
    <svg className="bars" viewBox="0 0 100 14" preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <rect className="bar-cpu" x="0" y="0" width={w(cpu)} height="5.5" rx="1.5" />
      {gpu !== null ? <rect className="bar-gpu" x="0" y="8" width={w(gpu)} height="5.5" rx="1.5" /> : null}
    </svg>
  );
}

export default async function Mine() {
  const [release, ua] = await Promise.all([loadRelease(), headers().then((h) => h.get("user-agent"))]);
  const detected = platformOf(ua);
  const first: OsId = detected === "windows" ? "windows" : "linux";
  const command = minerCommand({ gpu: true });
  const windowsCommand = command.replace("swanomaly-miner", ".\\swanomaly-miner.exe");

  const windows = (
    <div className="os-panel">
      <Callout tone="info" title="Status of the Windows build: built and tested, not yet published">
        <p>
          The native Windows miner is built and tested on one machine; it appears here with its checksum and signature when the signed release is published. Until then,
          use the WSL2 route below.
        </p>
      </Callout>
      <p>
        The native route needs no WSL and no Docker. The table packages carry a Windows engine (a <code>.dll</code>) next to the Linux one. Each package is
        signed, and the miner checks it against the release key before it loads it.
      </p>
      <Steps
        items={[
          [
            "Download and check",
            <p key="w1">
              Get the Windows miner (<code>swanomaly-miner.exe</code>, in a zip) from the <Link href="/download">download page</Link>. Compare its SHA-256 and check its
              signature before you run it. The programs have no commercial Windows certificate: once the checks
              pass, SmartScreen may still warn of an unknown publisher (More info, then Run anyway), and Smart App Control, when it is on, blocks them with no such
              button. We never ask you to turn off your antivirus or a Windows protection. <Link href="/download#warnings">What the warnings mean</Link>.
            </p>,
          ],
          [
            "Test the engines",
            <>
              <p>Extract the zip and open PowerShell in the folder. The self-test must report that every golden vector matches. If it does not, do not mine.</p>
              <Code label="PowerShell" copyLabel="the self-test command">{".\\swanomaly-miner.exe self-test"}</Code>
            </>,
          ],
          [
            "Run it",
            <>
              <p>
                Give the miner the entry points of the network and your payout address. Press Ctrl+C to stop. Leave out <code>--gpu</code> to mine on the processor.
              </p>
              <Code label="PowerShell" copyLabel="the miner command">{windowsCommand}</Code>
            </>,
          ],
        ]}
      />
      <h3>Until it is published: WSL2 or Docker</h3>
      <p>
        A Windows PC can mine through WSL2, the Linux layer built into Windows 10 and 11, with the Linux miner and the same signed packages. In a PowerShell opened as
        administrator install it and restart the PC. With an NVIDIA card, install the current NVIDIA driver for Windows, not one inside Ubuntu, and check that{" "}
        <code>nvidia-smi</code> lists your card before you add <code>--gpu</code>. Download the Linux miner into your Ubuntu home folder (not under <code>/mnt/c</code>, which is much
        slower), check it, make it executable and run the Linux command. Docker Desktop with its WSL2 engine also works, with <code>--gpus all</code> to give the container the card.
      </p>
      <Code label="PowerShell (administrator)" copyLabel="the WSL command">{"wsl --install"}</Code>
    </div>
  );

  const linux = (
    <div className="os-panel">
      <Steps
        items={[
          [
            "Download and check",
            <p key="l1">
              Get the Linux miner from the <Link href="/download">download page</Link> and check its SHA-256 and signature. For an NVIDIA card, install the current NVIDIA driver.
            </p>,
          ],
          [
            "Make it executable and test the engines",
            <>
              <p>The self-test checks every engine against its golden vectors before you trust it.</p>
              <Code label="Shell" copyLabel="the setup commands">{"chmod +x swanomaly-miner\n./swanomaly-miner self-test"}</Code>
            </>,
          ],
          [
            "Measure your machine, then mine",
            <>
              <p>
                The benchmark prints the attempts per second of your processor on the reference table. Then run the miner with the entry points of the network and your payout address.
              </p>
              <Code label="Shell" copyLabel="the benchmark command">{"./swanomaly-miner benchmark --table 1003"}</Code>
              <Code label="Shell" copyLabel="the miner command">{command}</Code>
            </>,
          ],
        ]}
      />
    </div>
  );

  // The archive is named by the release; until a release lists it, it cannot be downloaded.
  const hiveRelease = release?.files.some((f) => /hiveos/i.test(f.name)) ?? false;
  const hive = (
    <div className="os-panel">
      <Callout tone="note" title={hiveRelease ? "Not yet tested on a real rig" : "Not available yet, and not yet tested on a real rig"}>
        <p>
          {hiveRelease ? null : "No HiveOS archive can be downloaded today. "}It has only been tried on an Ubuntu 22.04 emulation of HiveOS. It needs a HiveOS image based on Ubuntu
          22.04 or later. For a graphics card it needs a recent NVIDIA driver and a Turing card (GTX 16, RTX 20) or newer: GTX 10xx and older cards have no engine.
        </p>
      </Callout>
      <p>
        The miner comes as a HiveOS custom-miner archive (<code>swanomaly-miner-hiveos-&lt;version&gt;.tar.gz</code>). {hiveRelease ? <>It is on the <Link href="/download">download page</Link>; check its SHA-256 first. </> : "Once it is on the download page, check its SHA-256 first. "}In
        the Hive web console, open Flight Sheets, choose Miner: Custom, then Setup Miner Config.
      </p>
      <Facts
        items={[
          ["Installation URL", <>The link of the <code>.tar.gz</code></>],
          ["Miner name", <code key="m">swanomaly-miner-hiveos</code>],
          ["Hash algorithm", "Leave it empty"],
          ["Wallet", `Your Swanomaly payout address (starts with ${NETWORK.addressPrefix})`],
          ["Pool URL", "Your node’s gRPC endpoint. Left empty, the miner uses the default public node of its release."],
          ["Extra config", <>Optional arguments, for example <code key="a">--threads 12</code>, <code key="b">--gpu</code> or <code key="c">--pool &lt;pool address&gt;</code></>],
        ]}
      />
      <p>
        The miner uses the processor, and with <code>--gpu</code> the card’s engine where the table package carries one. <code>--mode</code> chooses <code>cpu</code>, <code>gpu</code>, <code>cpu+gpu</code> or <code>auto</code>. Mining on several graphics cards is experimental: it has not yet been validated on several physical cards. Hive shows attempts per second as kH/s.
      </p>
    </div>
  );

  const linking = linkingOpen();

  return (
    <Page>
      <PageHero
        eyebrow="Mine"
        title="Mine with the machine you have"
        lead="Every attempt runs a scientific simulation, and every node can run it again to check it. A processor is enough to take part. An NVIDIA card is much faster on every launch table, and the seven mainnet launch packages are built with an NVIDIA engine next to the processor one, so mining favours machines with a card."
        seed={5}
      >
        <ButtonLink href="/download" arrow>
          Download
        </ButtonLink>
        <ButtonLink href={linking ? "/testnet#link" : "/testnet"} variant="secondary">
          {linking ? "Link your testnet address" : "Testnet program"}
        </ButtonLink>
      </PageHero>

      <Section id="steps" eyebrow="Start" title="Pick your system, then follow the steps">
        {MAINNET_LIVE ? null : (
          <Callout tone="info" title="The mainnet has not started">
            <p>
              The public testnet is closed and the mainnet has not started, so there is nothing to mine yet. The commands below carry the mainnet values: they work when the
              mainnet starts.
              {linking ? (
                <>
                  {" "}If you mined on the testnet, link your address before {LINK_DEADLINE}: <Link href="/testnet#link">how to link</Link>.
                </>
              ) : null}
            </p>
          </Callout>
        )}
        <div className="mine-status">
          <p className="detect">
            <Icon name={detected ? "check-circle" : "info"} size={20} />
            {detected === "windows" || detected === "linux"
              ? `Your browser says you are on ${detected === "windows" ? "Windows" : "Linux"}. The first tab is the one for it; the others are one click away.`
              : "The mining guide covers Windows and Linux, and HiveOS, which is not yet tested on a real rig. Pick yours."}
          </p>
          <p className="mine-state">
            <StatusChip status="now" />
            {release ? (
              <span>
                A signed release is published: version {release.version}, {release.date.slice(0, 10)}.
              </span>
            ) : (
              <span>No signed mainnet release is published yet; the miner appears on the download page with its checksums and signatures once one is.</span>
            )}
          </p>
        </div>
        <OsTabs
          initial={first}
          items={[
            { id: "windows", label: "Windows", icon: "cpu", panel: windows },
            { id: "linux", label: "Linux", icon: "cpu", panel: linux },
            { id: "hiveos", label: "HiveOS", icon: "layers", panel: hive },
          ]}
        />
        <Callout tone="note" title="Before you start, and after">
          <p>
            Create a wallet first: your keys are made on your device. Write the recovery phrase on paper, because nobody, including us, can recover it (see the <Link href="/wallet">wallet page</Link>).
          </p>
          <p>Once you mine, the explorer shows your shares and blocks by address. A reward can be spent after 720 blocks, about 24 hours.</p>
        </Callout>
      </Section>

      <Section id="cpu-gpu" eyebrow="Hardware" title="Processor or graphics card">
        <Cards cols={2}>
          <Card title="CPU" tag="Works on every table">
            <p>
              Every table has a processor engine, so no special hardware is needed. The miner uses all cores unless you cap the threads with <code>--threads</code>. Mining is
              steady work: expect your processor to run hot, and mind your electricity bill and your machine’s cooling.
            </p>
          </Card>
          <Card title="NVIDIA GPU" tag="In the launch packages">
            <p>
              Each of the seven mainnet launch tables has a CUDA engine, and the speeds below were measured with them. The mainnet launch packages are built with it next to the processor engine. If a package has no CUDA engine for your host, the miner
              warns you and mines on the processor. On the computer measured below the card is about 4 times faster than the
              processor on ATM-03 and about 57 times faster on SWX-04, so a machine with a card does several times the work of a processor-only machine: mining favours machines with a GPU.
            </p>
            <p>An NVIDIA card of the Turing generation (GTX 16, RTX 20) or newer, with a current driver, is needed: GTX 10xx and older cards have no engine. Other graphics cards, AMD included, are not used: such a computer mines on the processor. macOS is not supported: a Mac cannot mine the seven launch tables today.</p>
          </Card>
        </Cards>
        <h3>Measured speeds</h3>
        <p>
          One attempt is one run of the table’s simulator plus the final hash condition, so a Swanomaly “hash” is a whole simulation. Compare these numbers only with each
          other: they are attempts per second of this network.
        </p>
        <div className="table-scroll" tabIndex={0} role="region" aria-label="Measured attempts per second, processor and graphics card">
          <table className="ledger">
            <caption className="sr-only">Attempts per second measured on one machine</caption>
            <thead>
              <tr>
                <th scope="col">Table</th>
                <th scope="col">Name</th>
                <th scope="col" className="num">
                  CPU, H/s
                </th>
                <th scope="col" className="num">
                  GPU, H/s
                </th>
                <th scope="col" className="num">
                  GPU ÷ CPU
                </th>
                <th scope="col">
                  <span className="sr-only">Relative speed</span>
                  <span aria-hidden="true" className="legend">
                    <i className="bar-cpu" /> CPU <i className="bar-gpu" /> GPU
                  </span>
                </th>
              </tr>
            </thead>
            <tbody>
              {BENCH.map((b) => {
                const x = speedup(b.cpu, b.gpu);
                return (
                  <tr key={b.code}>
                    <th scope="row">{b.code}</th>
                    <td className="wrap-cell">{name(b.code)}</td>
                    <td className="num">{n(b.cpu)}</td>
                    <td className="num">{b.gpu === null ? "No CUDA engine" : n(b.gpu)}</td>
                    <td className="num">{x === null ? "–" : x < 1 ? `${x}× (CPU is faster)` : `${x}×`}</td>
                    <td className="bars-cell">
                      <Bars cpu={b.cpu} gpu={b.gpu} />
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <Callout tone="note" title="How to read this table">
          <p>
            One computer only: a laptop with a 24-thread processor and an NVIDIA RTX 5070 Ti, 8 seconds per engine, the median of three passes on a quiet machine on 16 December 2026 (ATM-03 after its GPU engine
            was repaired the same day). SWX-01 and FIN-01 were measured on their first versions; the launch packages are their second versions, which were not measured. Your numbers will differ with your hardware, its temperature and its power settings. These are speeds of one miner, not an
            estimate of what you will earn.
          </p>
        </Callout>
      </Section>

      <Section id="command-line" eyebrow="Command line" title="Run the miner yourself">
        <Code label="Linux shell. On Windows, use .\swanomaly-miner.exe." copyLabel="the miner command">
          {command}
        </Code>
        <ul>
          <li>
            <code>--payout</code> is the address that blocks and shares pay. It needs no key file. Create the address in your wallet.
          </li>
          <li>
            <code>--gpu</code> turns the graphics card on (<code>--gpu-device</code> picks one). Leave it out to mine on the processor.
          </li>
          <li>
            <code>--threads</code> limits the processor threads. <code>--blocks N</code> stops after N blocks, handy for a first test.
          </li>
          <li>
            <code>swanomaly-miner self-test</code> checks an engine against its golden vectors before you trust it.
          </li>
        </ul>
        <p>The miner downloads the signed table packages itself, checks each one against the release key, and mines only with a package it has verified.</p>
      </Section>

      <Section id="pools" eyebrow="Pools" title="Mining in a pool">
        <p>
          Pools are allowed, and you do not need to ask us. A pool is an operator that hands out block templates paying the pool’s own address, so every share and block its
          miners find pays the pool, and the pool then pays its miners off the chain, by its own accounting. The chain has no notion of a pool.
        </p>
        <ul>
          <li>
            Give the miner the pool’s address with <code>--pool &lt;pool address&gt;</code> and your own payout address with <code>--payout</code>. The miner then accepts only templates that pay
            exactly the pool’s address, so a pool cannot hand your rig work that pays someone else.
          </li>
          <li>
            That check protects the work, not the payouts. Once the pool is paid, whether and how much it pays you depends on its operator. Pick one you have reason to trust, and read
            how it counts shares and what fee it keeps.
          </li>
          <li>The reference pool is in the source repository and caps its fee at 10 %. The pool operator guide is written and will be published with the code; the node guide is on the <Link href="/run-a-node">run your own node</Link> page. Another pool may set its own terms.</li>
        </ul>
      </Section>

      <Section id="earn" eyebrow="Rewards" title="What you earn, and what you do not">
        <div className="split">
          <div className="pg-body">
            <p>
              Every subsidy is split: 10 % to the Development Fund and 90 % to miners. Of the miners’ 90 %, the block winner earns 30 % plus half of the fees, and 70 % goes to a share pool.
              A block pays the shares of its own round that it lists, at most 128: each is worth 1/1,024 of the pool, half for the miner of the share and half for
              the builder of the block. Once the pool has filled, about 65 % of the miners’ part goes to block builders and 35 % to share miners (measured on a development chain over 400 blocks: 65.1 % and 34.9 %). In era 0, once the 30-day launch ramp is over, a block of 10 SWNM pays 1.00 to the fund,
              2.70 to the winner and 6.30 to the share pool. About 64 shares are expected per block, with or without a pool; no amount or frequency is promised. What is not paid
              stays in the pool.
            </p>
            <p>
              Nobody can promise you a result: what you earn depends on your share of the network’s attempts, which keeps changing. Electricity and hardware wear are yours. Nothing here is a promise of any value or of a market.
            </p>
          </div>
          <div className="dg-frame">
            <RewardDiagram />
          </div>
        </div>
        <h3>The AI trained block by block</h3>
        <p>
          In the protocol, not yet scored. Each launch table has a small model that every full node advances by one step per block, in integer arithmetic, on records of a real public data file. Mining computes none of it (a full node on your computer would compute it), and more miners do not train it
          faster. Scoring starts at block 720 and the first score appears when the first window closes, at block 1,439. We promise no result: a model decides and confirms nothing. <Link href="/how-it-works#c4">How the AI works</Link>.
        </p>
        <h3>What is public</h3>
        <p>
          A winning attempt is public: its nonce and trace digest are in the block header, and every node replays it and every paid share. Your app shows your shares, blocks and rewards. Miners get
          their rewards and no right over any result, and a discovery is never announced by the protocol or by miners: only the founder confirms one. The <Link href="/legal/terms">terms</Link> say so in full.
        </p>
      </Section>
    </Page>
  );
}
