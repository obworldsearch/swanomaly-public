// Download (master brief §5, ADR 0070): every file with its SHA-256 and minisign signature, the signing key, how to
// check a file, and the first-launch warnings of unsigned installers. The visitor's system is read from the User-Agent
// on the server, so the page needs no script. When no release is published the page says so and shows no file. The key shown is the
// mainnet site signing key (lib/release.ts); the link tool of the testnet program is shared in the link channel, not listed here.
import type { Metadata } from "next";
import { headers } from "next/headers";
import Link from "next/link";

import { Hash } from "@swanomaly/ui/components";
import { t } from "@swanomaly/i18n";

import { ButtonLink, Callout, Code, Page, Section, StatusChip } from "@/components/blocks";
import { DeviceArt, DownloadArt } from "@/components/LaunchArt";
import { RELEASE_KEY_ID, RELEASE_PUBLIC_KEY, loadRelease, megabytes, platformOf, type Platform, type ReleaseFile } from "@/lib/release";
import { companion } from "@/lib/site";

import "../wow.css";

export const metadata: Metadata = { title: "Download", description: "Swanomaly downloads with their SHA-256 checksums and signatures, and how to check a file before you open it." };
export const dynamic = "force-dynamic";

const PLATFORM_NAME: Record<Platform, string> = { windows: "Windows", macos: "macOS", linux: "Linux", android: "Android" };

const WAITING = [
  { kind: "laptop", tag: "Windows, Linux", title: "Desktop app and miner", text: "The wallet and the miner for your computer, as installers and archives, signed with our own key.", state: "Waiting for the first signed release" },
  { kind: "phone", tag: "Android", title: "Android app", text: "Your wallet on your phone. Planned as a signed APK from this site, not from a store.", state: "Not available yet" },
  { kind: "browser", tag: "Any browser", title: "Web wallet", text: "Needs no download: it opens in your browser, and works on iPhone too.", state: "Opens in your browser" },
] as const;

function FileRow({ f }: { f: ReleaseFile }) {
  return (
    <tr>
      <td className="wrap-cell">
        <a href={f.url} download aria-label={t("web.download.downloadFile", { label: f.label })}>
          {f.label}
        </a>
        <div className="sub">{f.name}</div>
      </td>
      <td className="num">{t("web.download.mb", { size: megabytes(f.size) })}</td>
      <td>
        <Hash value={f.sha256} kind="hash" head={10} tail={8} />
      </td>
      <td>
        <a href={f.signature} aria-label={t("web.download.signatureLink", { name: f.name })}>
          .minisig
        </a>
      </td>
    </tr>
  );
}

export default async function Download() {
  const [release, ua] = await Promise.all([loadRelease(), headers().then((h) => h.get("user-agent"))]);
  const platform = platformOf(ua);
  // The node's side files (genesis, data, network) stay in the table below and are never offered as the visitor's download.
  const mine = release?.files.filter((f) => f.platform === platform && !["app-update", "genesis", "node-data", "network"].includes(f.kind)) ?? [];
  const wallet = companion("wallet");
  // Instructions for a system appear only when the release holds a file for it; what it does not hold is said to be unavailable.
  const holds = (system: Platform) => release?.files.some((f) => f.platform === system) ?? false;
  const hiveos = release?.files.some((f) => /hiveos/i.test(f.name)) ?? false;
  const missing = [
    holds("macos") ? null : "macOS",
    holds("android") ? null : "Android",
    hiveos ? null : "HiveOS",
  ].filter(Boolean);
  return (
    <Page>
      <header className="lp-hero grain vignette">
        <div className="lp-hero-inner">
          <div className="lp-copy">
            <p className="t-eyebrow enter">Download</p>
            <h1 className="t-page enter enter-1">{t("web.download.title")}</h1>
            <p className="t-lead enter enter-2">{t("web.download.intro")}</p>
            <ul className="lp-badges enter enter-2" role="list">
              <li>SHA-256 for every file</li>
              <li>Signed with one published key</li>
              <li>The same checks on every system</li>
            </ul>
            <div className="actions enter enter-3">
              {mine.length ? (
                mine.map((f) => (
                  <a key={f.name} href={f.url} download className="swn-btn" data-variant="primary" data-size="lg">
                    <span className="swn-btn__label">{t("web.download.downloadFile", { label: f.label })}</span>
                  </a>
                ))
              ) : (
                <ButtonLink href="#files" variant="primary" arrow>
                  See what is available
                </ButtonLink>
              )}
              <ButtonLink href="#check" variant="secondary">
                Check a file
              </ButtonLink>
            </div>
          </div>
          <div className="lp-art enter enter-2">
            <DownloadArt />
          </div>
        </div>
      </header>

      <Section id="files" eyebrow="Files" title={release ? t("web.download.allFiles") : "Signed builds are on their way"}>
        {release ? (
          <>
            <p className="mine-state">
              <StatusChip status="done" />
              <span>{t("web.download.version", { version: release.version, date: release.date.slice(0, 10) })}</span>
            </p>
            {missing.length ? <p>Not available yet: {missing.join(", ")}.</p> : null}
            {hiveos ? <p>The HiveOS archive is not yet tested on a real rig. Graphics cards need the NVIDIA Turing generation or newer: GTX 10xx and older cards have no engine.</p> : null}
            {mine.length ? (
              <div className="reco">
                <p className="t-eyebrow">
                  {t("web.download.recommended")}
                  {platform ? ` · ${PLATFORM_NAME[platform]}` : ""}
                </p>
                <div className="actions">
                  {mine.map((f) => (
                    <a key={f.name} href={f.url} download className="swn-btn" data-variant="primary" data-size="lg">
                      <span className="swn-btn__label">{t("web.download.downloadFile", { label: f.label })}</span>
                    </a>
                  ))}
                </div>
              </div>
            ) : null}
            <div className="table-scroll" tabIndex={0} role="region" aria-label="All files">
              <table className="ledger">
                <caption className="sr-only">Files of the published release</caption>
                <thead>
                  <tr>
                    <th scope="col">{t("web.download.file")}</th>
                    <th scope="col" className="num">
                      {t("web.download.size")}
                    </th>
                    <th scope="col">{t("web.download.sha256")}</th>
                    <th scope="col">{t("web.download.signature")}</th>
                  </tr>
                </thead>
                <tbody>
                  {release.files
                    .filter((f) => f.kind !== "app-update")
                    .map((f) => (
                      <FileRow key={f.name} f={f} />
                    ))}
                </tbody>
              </table>
            </div>
            <p>
              <a href={release.checksums}>{t("web.download.checksums")}</a> (<a href={`${release.checksums}.minisig`}>.minisig</a>)
            </p>
          </>
        ) : (
          <>
            <ul className="devices" role="list">
              {WAITING.map((d) => (
                <li key={d.title} className="device">
                  <div className="device-art">
                    <DeviceArt kind={d.kind} />
                  </div>
                  <p className="t-eyebrow">{d.tag}</p>
                  <h3>{d.title}</h3>
                  <p>{d.text}</p>
                  <p className="device-state">{d.state}</p>
                </li>
              ))}
            </ul>
            <p>
              Nothing is offered here until it is signed. {t("web.download.none")} The mining guide shows what each system needs, and the checks below work the same for every file once it appears.{" "}
              <Link href="/mine">Open the mining guide</Link>.
            </p>
          </>
        )}
        <Callout tone="note" title="The testnet program’s link tool is not on this page">
          <p>
            The signed <code>swanomaly-link</code> tool, which links a testnet address to a mainnet address, is shared in the link channel, not here, and it is not signed with the
            key below. How to get it, check it and use it is on the <Link href="/testnet#link">testnet program page</Link>.
          </p>
        </Callout>
      </Section>

      <Section id="node" eyebrow="Operators" title="Run your own node">
        <p>
          A full node checks every block on your own computer. Which files it needs and how to start it: <Link href="/run-a-node">run your own node</Link>.
        </p>
      </Section>

      <Section id="key" eyebrow="Trust" title={t("web.download.keyTitle")}>
        <p>{t("web.download.keyBody", { keyId: RELEASE_KEY_ID })}</p>
        <Code label={`Minisign public key · ${RELEASE_KEY_ID}`} copyLabel="the signing key" wrap>
          {RELEASE_PUBLIC_KEY}
        </Code>
      </Section>

      <Section id="check" eyebrow="Verify" title={t("web.download.verifyTitle")} lead={t("web.download.verifyIntro")}>
        <h3>{t("web.download.verifyWindows")}</h3>
        <Code label="PowerShell" copyLabel="the Windows check commands">{`Get-FileHash .\\<file> -Algorithm SHA256\nminisign -Vm <file> -P ${RELEASE_PUBLIC_KEY}`}</Code>
        {holds("macos") ? (
          <>
            <h3>{t("web.download.verifyMac")}</h3>
            <Code label="Terminal" copyLabel="the macOS check commands">{`shasum -a 256 <file>\nminisign -Vm <file> -P ${RELEASE_PUBLIC_KEY}`}</Code>
          </>
        ) : null}
        <h3>{t("web.download.verifyLinux")}</h3>
        <Code label="Shell" copyLabel="the Linux check commands">{`sha256sum -c SHA256SUMS --ignore-missing\nminisign -Vm SHA256SUMS -P ${RELEASE_PUBLIC_KEY}\nminisign -Vm <file> -P ${RELEASE_PUBLIC_KEY}`}</Code>
        <Callout tone="note">
          <p>{t("web.download.verifyOk")}</p>
        </Callout>
      </Section>

      <Section id="warnings" eyebrow="First launch" title={t("web.download.warningsTitle")} lead={t("web.download.warningsIntro")}>
        <ul>
          <li>{t("web.download.warnWindows")}</li>
          {holds("macos") ? <li>{t("web.download.warnMac")}</li> : null}
          <li>{t("web.download.warnLinux")}</li>
          {holds("android") ? <li>{t("web.download.warnAndroid")}</li> : null}
        </ul>
        <h3>{t("web.download.iphoneTitle")}</h3>
        <p>{t("web.download.iphoneBody")}</p>
        <p>
          <a href={wallet}>{t("web.download.iphoneLink")}</a>
        </p>
      </Section>
    </Page>
  );
}
