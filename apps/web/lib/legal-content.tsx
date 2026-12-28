// The legal pages of the website (English only, master brief rule 7). They state what the project and its code really do
// today, drawn from an internal working paper and checked against the code survey of an internal working paper Nothing is invented: a fact the
// founder must supply (operator identity, contact addresses) is read from lib/operator.ts and lib/contact.ts and is shown only
// when set. This is not legal advice.
import Link from "next/link";
import type { ReactNode } from "react";

import { reach } from "@/lib/contact";
import { operator } from "@/lib/operator";
import { SOURCE_URL } from "@/lib/site";

export interface LegalPage {
  slug: string;
  title: string;
  summary: string;
  /** Shown in the index and at the top of the page. */
  updated: string;
  body: () => ReactNode;
}

export const LEGAL_UPDATED = "24 December 2026";
/** The terms of use and the legal notice: what they say of the source code was corrected. */
const LICENCE_UPDATED = "28 December 2026";

function Mail({ kind }: { kind: "security" | "privacy" | "general" }): ReactNode {
  const to = reach(kind);
  return to ? (
    <a href={`mailto:${to}`} className="underline">
      {to}
    </a>
  ) : (
    <Link href="/contact" className="underline">
      the contact page
    </Link>
  );
}

const TERMS = (): ReactNode => (
  <>
    <p>
      These terms are the agreement between you and the Swanomaly project (“Swanomaly”, “we”) for the website, the explorer, the web wallet, the desktop and
      mobile apps, the Swanomaly Miner, the public API and the device relay (the “Services”). The Swanomaly network itself is run by independent node operators
      and miners; we do not control your use of it beyond the software we provide. The miner software is also licensed under the{" "}
      <Link href="/legal/miner-licence">miner licence</Link>, which prevails for the software.
    </p>
    <p>By using the Services you accept these terms. If you do not accept them, do not use the Services. You must be at least 18, or of the age of majority where you live if higher.</p>

    <h2>1. No promise of value, no investment</h2>
    <ul>
      <li>SWNM is the native coin of the Swanomaly network. <strong>We make no promise about its value, price, liquidity or transferability.</strong> It may lose its value in part or in full.</li>
      <li>Holding or mining SWNM gives you no right to profits, revenue, assets, shares, dividends or votes, no claim on the project, and no right to any discovery, result or dataset.</li>
      <li>Nothing in the Services is investment, financial, legal or tax advice, or an offer or solicitation to buy or sell any crypto-asset or financial instrument.</li>
      <li>We do not sell SWNM through the Services, do not operate an exchange, and do not hold your coins.</li>
      <li>The public testnet is closed. Its coin, tSWNM, had no value and was not traded anywhere.</li>
    </ul>

    <h2>2. Wallets: you keep your keys</h2>
    <ul>
      <li>Swanomaly wallets are non-custodial. Your recovery phrase and private keys are created and kept on your device. We never receive them and cannot recover them.</li>
      <li>If you lose your recovery phrase, nobody, including us, can restore access to your coins.</li>
      <li>We cannot reverse, cancel or refund a transaction. A recent block can still be replaced by another branch of the chain, so a payment becomes more certain with each block added after it.</li>
    </ul>

    <h2>3. Mining</h2>
    <ul>
      <li>Mining is permissionless: we do not register miners and do not ask for your identity to mine.</li>
      <li>Rewards follow the published protocol rules only. We do not guarantee that you will find blocks or shares, that the network will accept your submissions, that rewards will cover your costs, or that the network will keep running.</li>
      <li>A share or block counts only if the nodes accept it under the protocol rules, after replaying it. The protocol’s verdict is final for rewards.</li>
      <li>You are responsible for your hardware, its temperature and power settings, your electricity costs, and the rules of the place where you mine (building, landlord, employer or university rules).</li>
      <li>You are solely responsible for declaring and paying any tax on rewards.</li>
    </ul>

    <h2>4. Results and discoveries</h2>
    <ul>
      <li>
        On the network, the winning attempt of every block and the shares that nodes replay are public: a block header carries the nonce and the trace digest,
        and anyone can run the attempt again.
      </li>
      <li>
        You obtain no right of any kind in any discovery, analysis, candidate, catalogue, dataset or other result that the project derives from them (“Results”),
        and you are never named on a discovery. A reward paid in SWNM under the published rules is the only thing you receive.
      </li>
      <li>Only the founder confirms a discovery. Neither the protocol nor any miner announces one.</li>
      <li>To the extent any right could arise in your favour in a Result, you assign it to the project, worldwide, for the full legal term, to the extent the law allows.</li>
      <li>You must not tamper with the attempts, nonces or shares that the Software sends to the network, or interfere with the engines’ protections.</li>
    </ul>

    <h2>5. Acceptable use</h2>
    <p>
      You must not: break the law or sanctions; attack, overload or probe the network, our nodes, our APIs, the relay or our infrastructure outside
      responsible disclosure (see <Link href="/security">Security</Link>); submit forged, replayed or manipulated shares or blocks; run several identities to
      abuse a programme; scrape the explorer or the API beyond their rate limits; use the Services to launder money, finance terrorism or evade sanctions;
      impersonate Swanomaly; or use the Swanomaly name and logo to suggest an endorsement.
    </p>

    <h2>6. Sanctions</h2>
    <p>
      You may not use the Services if you are located in, resident in, or acting for a country or territory under comprehensive EU, UK, US or UN sanctions, or
      if you appear on a sanctions list. We may block access and refuse payouts of any programme we run to such persons.
    </p>

    <h2>7. Our software and content</h2>
    <p>
      The code in the project&apos;s <a href={SOURCE_URL} rel="noopener noreferrer">source repository</a> is open source, under the Apache License, Version 2.0, and
      that licence governs your rights over it. The Services themselves, the Swanomaly name and logos, and anything that is not in the source repository belong to
      the project or its licensors. We grant you a personal, non-exclusive, non-transferable, revocable right to use them as offered, under these terms.
      Open-source components stay under their own licences; nothing here restricts your rights under them or under the Apache License.
    </p>

    <h2>8. Availability and changes</h2>
    <p>
      The Services are provided “as is” and “as available”. We may change, suspend or stop any part of them, including table packages and supported platforms.
      We may update these terms; for a material change we give notice on this website, and continued use after the notice
      means acceptance.
    </p>

    <h2>9. Liability</h2>
    <ul>
      <li>Nothing here limits liability that cannot be limited by law, including for death or personal injury caused by negligence, for fraud or gross negligence, or your rights as a consumer under the mandatory law of your country.</li>
      <li>Subject to that, we are not liable for loss of SWNM caused by lost keys or recovery phrases, transactions you sign, network forks, consensus failures, market prices, rewards you did not obtain, electricity or hardware costs, or indirect losses.</li>
      <li>Simulation outputs are models, not forecasts of real-world events.</li>
    </ul>

    <h2>10. Ending, law and contact</h2>
    <p>
      You may stop using the Services at any time. We may suspend or end your access if you breach these terms; sections 1, 4, 7 and 9 survive. If you are a
      consumer, the mandatory consumer-protection rules of the country where you live continue to apply. Questions: <Mail kind="general" />.
    </p>
  </>
);

const PRIVACY = (): ReactNode => {
  const o = operator();
  return (
    <>
      <p>This notice says what personal data the Services process, why, and for how long. It describes what the software does today.</p>

      <h2>In short</h2>
      <ul>
        <li>We use no advertising, no trackers and no third-party analytics. The website sets no cookies.</li>
        <li>Your wallet keys and recovery phrase stay on your device. We never receive them.</li>
        <li>Mining needs no account, no name and no email.</li>
        <li>Winning attempts and the shares that nodes replay are public, like everything written to the blockchain. They carry a miner address, a nonce and a simulation result, not your name.</li>
        <li>Everything written to the public blockchain, such as addresses, amounts and transactions, is public and permanent. Nobody, including us, can delete it.</li>
      </ul>

      <h2>Who is responsible</h2>
      <p>
        {o.name ? <>{o.name}{o.address ? `, ${o.address}` : ""}, is</> : <>The Swanomaly project is</>} the controller of the personal data described here. Contact:{" "}
        <Mail kind="privacy" />. See also the <Link href="/legal/notice">legal notice</Link>.
      </p>

      <h2>What we process</h2>
      <div className="table-scroll" tabIndex={0} role="region" aria-label="Personal data we process">
        <table>
          <thead>
            <tr>
              <th scope="col">What</th>
              <th scope="col">Why</th>
              <th scope="col">Basis</th>
              <th scope="col">How long</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>Website, explorer, wallet pages: IP address, browser type, page and time, in the web server’s logs</td>
              <td>Serve the pages and protect against abuse</td>
              <td>Legitimate interest in running a secure service</td>
              <td>A short, limited period; never used for analytics</td>
            </tr>
            <tr>
              <td>Theme choice (dark or light)</td>
              <td>Remember your display choice</td>
              <td>Stored only in your browser; we never receive it</td>
              <td>Until you clear it</td>
            </tr>
            <tr>
              <td>Public API: IP address</td>
              <td>Apply fair-use rate limits</td>
              <td>Legitimate interest</td>
              <td>Held in memory only</td>
            </tr>
            <tr>
              <td>Mining: IP address of the connection to a node or work service we run, and the payout address of your templates, shares and blocks</td>
              <td>Hand out work, relay shares and blocks, and fight abuse</td>
              <td>Performance of the terms</td>
              <td>Connection logs for a limited period; shares and blocks are public once a block includes them</td>
            </tr>
            <tr>
              <td>Phone and mining-computer pairing (mobile app, not offered in the current version): a relay key and encrypted messages we cannot read</td>
              <td>Carry messages between your phone and your rig</td>
              <td>Performance of the terms</td>
              <td>Undelivered messages: 24 hours</td>
            </tr>
            <tr>
              <td>Payment notifications (mobile app, not offered in the current version; only if you turn them on): a push token and up to 20 addresses you choose to watch</td>
              <td>Tell you when a watched address is paid</td>
              <td>Your request when you turn it on</td>
              <td>30 days unless renewed; deleted when you turn it off</td>
            </tr>
            <tr>
              <td>Messages you send us (email or community channels)</td>
              <td>Answer you</td>
              <td>Legitimate interest, or steps before a contract</td>
              <td>As long as needed to answer, then deleted</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p>We do not take decisions about you based solely on automated processing that have legal or similarly significant effects.</p>

      <h2>Blockchain addresses are permanent</h2>
      <p>
        An address can become personal data if it can be linked to you. Transactions, balances, block rewards and share payouts are published on the Swanomaly
        blockchain by design and copied by every node in the world. They cannot be changed or erased. Think before you link your identity to an address.
      </p>

      <h2>What a node and a miner publish</h2>
      <p>
        A miner’s payout address appears in the templates it works on, in the shares it finds and in the blocks it wins. The nonce and the trace digest of a
        winning attempt are in the block header, and the paid shares are listed in the block. A node relays blocks, shares and transactions to its peers, which
        see its IP address. A pool operator sees the addresses and shares of its own miners; how it handles them is its own matter, not ours.
      </p>

      <h2>Who receives data, and where</h2>
      <ul>
        <li>Our servers are rented from a hosting provider (Contabo) and are located in the United Kingdom, the United States and Japan. The website is served from the United States. Hosting providers act as processors.</li>
        <li>Google’s push service (Firebase Cloud Messaging) would be used only if payment notifications were offered on Android and you turned them on; they are not offered in the current version. The notification text would contain no amount and no address.</li>
        <li>Authorities, where the law requires it.</li>
      </ul>
      <p>We never sell personal data and never share it for advertising. Where data leaves the European Economic Area, we rely on an adequacy decision or on standard contractual clauses; ask us for a copy of the safeguards.</p>

      <h2>Your rights</h2>
      <p>
        You can ask to access, correct or erase your data, to restrict or object to its processing, and to receive it in a portable format. Where we rely on
        consent you can withdraw it at any time. We answer within one month. Erasure cannot reach data on the public blockchain. Write to <Mail kind="privacy" />.
        You can complain to the data protection authority of the country where you live or work.
      </p>

      <h2>Children and security</h2>
      <p>
        The Services are not for people under 18. We use encryption in transit, end-to-end encryption for phone and rig messages, strict browser security
        policies and least-privilege access. No system is perfectly secure; where the law requires it we will notify the authority and you of a breach.
      </p>

      <h2>Changes</h2>
      <p>We will post any change here and, for a material change, in the apps.</p>
    </>
  );
};

const COOKIES = (): ReactNode => (
  <>
    <p><strong>We do not use cookies</strong> on the website, the explorer or the web wallet, and no advertising, social-media or third-party analytics trackers.</p>
    <p>Your browser stores a few items locally because you asked for the feature. They never leave your device and are not used to track you.</p>
    <div className="table-scroll" tabIndex={0} role="region" aria-label="Items stored in your browser">
      <table>
        <thead>
          <tr>
            <th scope="col">Item</th>
            <th scope="col">Where</th>
            <th scope="col">Purpose</th>
            <th scope="col">Lifetime</th>
          </tr>
        </thead>
        <tbody>
          <tr>
            <td><code>theme</code></td>
            <td>Local storage (website, explorer, web wallet)</td>
            <td>Remembers the dark or light theme</td>
            <td>Until you clear it</td>
          </tr>
          <tr>
            <td>Encrypted wallet vault</td>
            <td>IndexedDB (web wallet)</td>
            <td>Keeps your wallet on your device, encrypted with your password</td>
            <td>Until you remove the wallet</td>
          </tr>
          <tr>
            <td><code>swanomaly.*</code> keys</td>
            <td>Local storage (mobile app, web build)</td>
            <td>App settings and the encrypted wallet record</td>
            <td>Until you remove them</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p>These items are strictly necessary for features you request, so they need no consent.</p>
    <p>
      If we ever add a tracker that is not strictly necessary, we will ask for your consent first, with “Refuse” as easy as “Accept”, and nothing
      non-essential will run until you accept. This page will say so before it happens.
    </p>
  </>
);

const RISK = (): ReactNode => (
  <>
    <p>Read this before you mine, hold or use any Swanomaly coin. It is not a complete list, and it is not advice.</p>
    <h2>Value</h2>
    <ul>
      <li><strong>SWNM may lose its value in part or in full.</strong> We make no promise of price, liquidity, listing, or that a market will ever exist.</li>
      <li>The public testnet is closed. Its coin, tSWNM, had no value and was not traded anywhere.</li>
      <li>SWNM gives no right to profits, revenue, assets, votes or results of the project. Nothing here is investment, financial, legal or tax advice.</li>
    </ul>
    <h2>Mining</h2>
    <ul>
      <li>You may find no block and no share, or earn less than your electricity and hardware cost. Difficulty adjusts to the network; rewards depend on your share of its attempts.</li>
      <li>Mining runs your hardware hard. Heat, noise and wear are your responsibility; set power and temperature limits.</li>
      <li>A pool operator holds the payouts of its miners. The chain cannot make a pool pay you.</li>
    </ul>
    <h2>Keys and transactions</h2>
    <ul>
      <li>Wallets are non-custodial. If you lose your recovery phrase, nobody can restore your coins. If someone else gets it, they can take them.</li>
      <li>We cannot reverse a transaction. Check the address before you send.</li>
      <li>Scammers pretend to be us. We never ask for your recovery phrase, your password, or a payment to “unlock” coins.</li>
    </ul>
    <h2>Technology</h2>
    <ul>
      <li>The network is new and has not had an external audit yet. Bugs, forks, outages and consensus failures can happen, and can cost money.</li>
      <li>Every full node replays each winning attempt and each paid share. A bug that makes two nodes disagree on a result can split the network, and replaying costs every node computing time. The replay rules are new and have not had an external review.</li>
      <li>The consensus rules can change after the launch by announced protocol upgrades. An upgrade is meant to keep the history and the balances, but a new rule can contain a bug, and if some operators do not install it the network can split into two chains.</li>
      <li>An ordinary upgrade is meant to be announced at least 30 days ahead. A critical security flaw may be fixed on much shorter notice, leaving little time to check the fix or to react.</li>
      <li>Today the founder holds all the keys of the Table Council and of the Development Fund. This is control by one person. Bringing in independent holders is an intention, not a feature.</li>
      <li>With two Council keys, table weights can be changed so that one table is drawn almost every time, and every table but one can be switched off for good without a software upgrade. The code does not let these keys remove the last table that can be drawn, nor add or upgrade a table.</li>
      <li>The project commits not to change the monetary rules (supply cap, emission, split, burns, balances) by an upgrade. That is a commitment backed by the code, not a technical impossibility.</li>
      <li>Cryptography ages. Accounts can add post-quantum signatures, a recent feature that is not widely tried.</li>
    </ul>
    <h2>Simulations are not forecasts</h2>
    <p>
      Simulation-based insight. Not a real-world forecast. A rare scenario produced by a model is not a scientific finding, and the project claims no
      discovery.
    </p>
    <h2>Law and tax</h2>
    <ul>
      <li>Rules about crypto-assets differ by country and change. Check what applies to you, including whether you may take part where you live.</li>
      <li>You are responsible for declaring and paying any tax on what you earn.</li>
    </ul>
  </>
);

const SAFETY = (): ReactNode => (
  <>
    <p>
      Swanomaly studies natural hazards, accidents and systemic failures to help prevent harm. It never builds a table whose output would help someone cause
      harm, whoever asks and whatever they pay.
    </p>
    <h2>Never built, proposed, sponsored or run</h2>
    <ul>
      <li>Searches that would increase the transmissibility, virulence, host range, immune escape or drug resistance of a pathogen, and any pathogen, toxin or protein design aimed at harm.</li>
      <li>Effects, dispersal or delivery of chemical, biological, radiological or nuclear weapons, and weapons physics of any kind.</li>
      <li>Design or optimisation of explosives, energetic materials or blast effects.</li>
      <li>Attack planning: optimising harm against people, crowds, buildings, infrastructure or named targets, including terrorism scenarios.</li>
      <li>Cyber offence: exploit generation, vulnerability discovery in real software or systems, malware design.</li>
      <li>Surveillance, profiling, de-anonymisation or targeting of individuals.</li>
      <li>Manipulation strategies for elections, real financial markets or disinformation campaigns meant for deployment.</li>
      <li>Weapons systems and autonomous targeting.</li>
    </ul>
    <h2>What is allowed</h2>
    <ul>
      <li>Natural hazards, accidents, reliability and systemic risk, studied for protection and planning.</li>
      <li>Generic or synthetic systems: synthetic grids, generic reactors, synthetic cities.</li>
      <li>Abstract models where a domain is sensitive: cyber tables use epidemic-style spread on synthetic graphs with no exploit content, and health tables model spread and capacity with no microbiology.</li>
    </ul>
    <h2>Real assets</h2>
    <p>
      Models of a real, identifiable asset, such as a specific grid, dam, pipeline or city, are allowed only for the asset’s owner or with the owner’s written
      authorisation. They run only in the project’s private compute environment, never on miners and never in the on-chain draw.
    </p>
    <h2>Review</h2>
    <ul>
      <li>A Safety Review Board, chaired by the founder, reviews every table proposal, every new version and every engagement on a real asset before work starts. When in doubt, the answer is no.</li>
      <li>If a safety issue is found in an active table, the table is deprecated with immediate effect.</li>
      <li>Sensitive outputs need clearance before any release or publication.</li>
    </ul>
    <p>If you think a table or a result breaches this policy, tell us through <Link href="/security">Security</Link> or <Link href="/contact">Contact</Link>.</p>
  </>
);

const NOTICE = (): ReactNode => {
  const o = operator();
  const rows: Array<[string, string]> = [];
  if (o.name) rows.push(["Publisher", o.name]);
  if (o.form) rows.push(["Legal form", o.form]);
  if (o.address) rows.push(["Registered office", o.address]);
  if (o.registration) rows.push(["Registration", o.registration]);
  if (o.vat) rows.push(["VAT number", o.vat]);
  if (o.phone) rows.push(["Telephone", o.phone]);
  if (o.publicationDirector) rows.push(["Publication director", o.publicationDirector]);
  return (
    <>
      <h2>Publisher</h2>
      {rows.length > 0 ? (
        <table>
          <tbody>
            {rows.map(([k, v]) => (
              <tr key={k}>
                <th scope="row">{k}</th>
                <td>{v}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p>Swanomaly is an early-stage project. The legal identity of its operator is not published on this page yet, and no company is named here.</p>
      )}
      <p>Contact: <Mail kind="general" />.</p>

      <h2>Hosting</h2>
      <p>
        The website, the explorer, the API and the network’s nodes run on servers rented from Contabo (contabo.com), located in the United Kingdom, the United
        States and Japan. The website is served from the United States.
      </p>

      <h2>Regulatory status</h2>
      <p>
        Swanomaly does not provide custody, exchange, trading or transfer services for crypto-assets, does not sell SWNM through this website, and is not an
        authorised crypto-asset service provider. This website is not an offer to the public of any crypto-asset.
      </p>

      <h2>Intellectual property</h2>
      <p>
        The code in the project&apos;s <a href={SOURCE_URL} rel="noopener noreferrer">source repository</a> is open source, under the{" "}
        <strong>Apache License, Version 2.0</strong>: you may use, copy, change and share it as that licence says.
      </p>
      <p>
        That licence does not cover the Swanomaly name, the logos, the seal symbol and the SWNM ticker. They belong to the project. You may use the files of the{" "}
        <Link href="/brand">media kit</Link> to write about the project or to list it, and not to present something else as Swanomaly. Anything on this website that is
        not in the source repository belongs to the project or its licensors. Open-source components stay under their own licences.
      </p>

      <h2>Simulation notice</h2>
      <p>Simulation-based insight. Not a real-world forecast. The content describes events in simulation models, not facts about the world.</p>

      <h2>No advice</h2>
      <p>Nothing on this website is investment, financial, legal or tax advice. SWNM may lose its value in part or in full.</p>

      <h2>Reports</h2>
      <p>
        Security reports: see <Link href="/security">Security</Link>. Privacy requests: <Mail kind="privacy" />. To report illegal content: <Mail kind="general" />.
      </p>
    </>
  );
};

const TESTNET_RULES = (): ReactNode => (
  <>
    <p>The Swanomaly public testnet closed at block 6,138. These rules still govern the testnet program: how testnet work is counted, how addresses are linked, and abuse review. They come with the <Link href="/legal/terms">terms of use</Link> and the <Link href="/legal/miner-licence">miner licence</Link>.</p>

    <h2>1. What the testnet was</h2>
    <p>
      The testnet was a test network of Swanomaly. It ran an earlier design, to test the software, measure performance and measure simulation tables. It is closed, and its
      final ledger is frozen.
    </p>

    <h2>2. No promise of value</h2>
    <ul>
      <li><strong>Testnet coins (tSWNM) have no value</strong>, and cannot be sold or exchanged for SWNM.</li>
      <li>We do not promise that SWNM will have any value, liquidity or market. Taking part is not an investment.</li>
      <li>The testnet program that rewards testnet participants has its own published rules (the testnet page). They promise no value and no market.</li>
    </ul>

    <h2>3. Who may take part</h2>
    <ul>
      <li>You must be at least 18 and legally able to accept these rules.</li>
      <li>Excluded: persons located in, resident in or acting for a country or territory under comprehensive EU, UK, US or UN sanctions; persons on any sanctions list; persons barred by their employer or by local law.</li>
      <li>Use only hardware you own or are allowed to use.</li>
    </ul>

    <h2>4. Anti-abuse</h2>
    <p>We may disqualify a participant and cancel their testnet rewards if we reasonably find:</p>
    <ul>
      <li>forged, replayed or manipulated shares or blocks, or any attempt to tamper with the engines, the table packages or the replay;</li>
      <li>use of compromised machines, botnets, or cloud or employer resources without authorisation;</li>
      <li>attacks on the testnet, other participants or our infrastructure outside responsible disclosure;</li>
      <li>collusion to manipulate difficulty or rewards;</li>
      <li>tampering with attempts, nonces or shares, or any other breach of the miner licence page.</li>
    </ul>
    <p>Exploiting a bug instead of reporting it can cost you your testnet rewards. Report it through <Link href="/security">Security</Link>.</p>

    <h2>5. Results</h2>
    <p>Winning attempts and replayed shares on the testnet are public. Participants receive no right in any discovery or other result and are never named on one (terms of use, section 4).</p>

    <h2>6. Data</h2>
    <p>What we process about testnet participants is described in the <Link href="/legal/privacy">privacy notice</Link>.</p>

    <h2>7. Changes</h2>
    <p>We may change these rules, with notice on the <Link href="/testnet">testnet page</Link>.</p>
  </>
);

const MINER_LICENCE = (): ReactNode => (
  <>
    <p>
      This page summarises how the Swanomaly Miner, the desktop app, the mining engines (CPU and GPU), the table simulators and the signed table packages (the
      “Software”) are licensed. The terms of use apply in addition; this page prevails for the Software.
    </p>

    <h2>1. Open source</h2>
    <p>
      The source code of the Software is published in the project&apos;s source repository under the <strong>Apache License, Version 2.0</strong>. That licence, and not
      this page, governs your rights to use, copy, modify and distribute the source code, and it comes with its own notice and warranty terms. It does not grant any right
      to the Swanomaly name or logo, or to the project&apos;s signing keys.
    </p>

    <h2>2. Official builds</h2>
    <p>
      The signed packages on the <Link href="/download">download page</Link> are the official builds of that source. Check their signature before you run them. You may
      also build the Software yourself. A modified build is not an official build: do not distribute it as one, and do not sign it with a key that looks like the project&apos;s.
    </p>
    <p>
      <strong>Pools.</strong> You may run a mining pool, or join one, and you do not need to ask us. A pool is an operator whose own address is the miner address of the
      templates it hands out, so the protocol pays the pool, and the pool pays its members by its own accounting.
    </p>

    <h2>3. What the network expects of you</h2>
    <ul>
      <li>Do not tamper with the attempts, nonces or shares you send to the network, and do not weaken the checks that verify them.</li>
      <li>Use the official signed table packages on the official network: a network that uses other packages is another network.</li>
    </ul>

    <h2>4. Results</h2>
    <p>
      Winning attempts and the shares that nodes replay are public, as the protocol requires. As the terms of use set out, you receive the SWNM rewards the
      protocol pays you and nothing else: no right in any discovery or other result.
    </p>

    <h2>5. Updates and warranty</h2>
    <ul>
      <li>The Software may download signed updates and table packages and verify them. Updates may be required to keep mining. Do not use tampered packages.</li>
      <li>To the extent the law allows, the Software is provided “as is”, without warranty of any level of rewards or uninterrupted operation. Mining uses your hardware intensively.</li>
      <li>The project is not liable for damage to hardware run outside its manufacturer’s limits, electricity costs, lost rewards or indirect loss, except where the law does not allow it.</li>
    </ul>

    <h2>6. Ending</h2>
    <p>Rewards already credited on-chain are yours. If you breach the rules of the network or of this page, the project may stop supporting your builds and may exclude you from the testnet program.</p>
  </>
);

const THIRD_PARTY = (): ReactNode => (
  <>
    <p>Swanomaly is built on the work of many open-source projects, and we are grateful for it.</p>
    <h2>Our policy</h2>
    <ul>
      <li>We use components under permissive licences: MIT, Apache-2.0, BSD, ISC, Zlib and MPL-2.0.</li>
      <li>We never link code under the GPL, the AGPL or the SSPL into our software.</li>
      <li>A build’s dependencies are checked against this list before it is released.</li>
    </ul>
    <h2>Libraries under the LGPL</h2>
    <p>
      The Linux builds of the desktop app use WebKitGTK and other libraries under the GNU Lesser General Public License, version 2.1. You may modify those
      libraries and relink the app with your version; ask us for their corresponding source. This does not extend to the mining engines or the table
      packages, which are separate programs.
    </p>
    <h2>The full list</h2>
    <p>
      A complete list of the components of a release and their licences is being prepared. Until it is published here, ask us for it: <Mail kind="general" />.
    </p>
  </>
);

export const LEGAL_PAGES: readonly LegalPage[] = [
  { slug: "terms", title: "Terms of use", summary: "The agreement for the website, wallets, miner and API: no promise of value, your keys, results, acceptable use.", updated: LICENCE_UPDATED, body: TERMS },
  { slug: "privacy", title: "Privacy notice", summary: "What we process, why, for how long, and your rights. No trackers, no cookies.", updated: LEGAL_UPDATED, body: PRIVACY },
  { slug: "cookies", title: "Cookies and storage", summary: "We set no cookies. What your browser keeps locally, and why.", updated: LEGAL_UPDATED, body: COOKIES },
  { slug: "risk", title: "Risk disclosure", summary: "The risks of mining and holding SWNM, in plain words.", updated: LEGAL_UPDATED, body: RISK },
  { slug: "safety", title: "Safety policy", summary: "What Swanomaly never builds, what is allowed, and how it is reviewed.", updated: LEGAL_UPDATED, body: SAFETY },
  { slug: "notice", title: "Legal notice", summary: "Who publishes the site, where it is hosted, and its regulatory status.", updated: LICENCE_UPDATED, body: NOTICE },
  { slug: "testnet", title: "Testnet rules", summary: "The rules that still govern the testnet program: who may take part, what we ask and what we promise.", updated: LEGAL_UPDATED, body: TESTNET_RULES },
  { slug: "miner-licence", title: "Miner licence", summary: "How the Swanomaly Miner and its table packages are licensed: Apache-2.0 source, official signed builds.", updated: LEGAL_UPDATED, body: MINER_LICENCE },
  { slug: "third-party", title: "Third-party software", summary: "The open-source components we build on, and our licence policy.", updated: LEGAL_UPDATED, body: THIRD_PARTY },
];

export function legalPage(slug: string): LegalPage | undefined {
  return LEGAL_PAGES.find((p) => p.slug === slug);
}
