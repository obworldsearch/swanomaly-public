// Download (master brief §5, ADR 0070): every file with its SHA-256 and minisign signature, the signing key, how to
// check a file, and the first-launch warnings of unsigned installers. The visitor's system is read from the User-Agent
// on the server, so the page needs no script. When no release is published the page says so and shows no file.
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
  { kind: "laptop", tag: "Windows, macOS, Linux", title: "Desktop app and miner", text: "The wallet and the miner for your computer, as signed installers and archives." },
  { kind: "phone", tag: "Android", title: "Android app", text: "Watch your mining computer, and get a note when an address you follow is paid." },
  { kind: "browser", tag: "Any browser", title: "Web wallet", text: "Needs no download: it opens in your browser, and works on iPhone too." },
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
  const mine = release?.files.filter((f) => f.platform === platform && f.kind !== "app-update") ?? [];
  const wallet = companion("wallet");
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
                  <p className="device-state">Waiting for the first signed release</p>
                </li>
              ))}
            </ul>
            <p>
              Nothing is offered here until it is signed. {t("web.download.none")} The mining guide shows what each system needs, and the checks below work the same for every file once it appears.{" "}
              <Link href="/mine">Open the mining guide</Link>.
            </p>
          </>
        )}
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
        <h3>{t("web.download.verifyMac")}</h3>
        <Code label="Terminal" copyLabel="the macOS check commands">{`shasum -a 256 <file>\nminisign -Vm <file> -P ${RELEASE_PUBLIC_KEY}`}</Code>
        <h3>{t("web.download.verifyLinux")}</h3>
        <Code label="Shell" copyLabel="the Linux check commands">{`sha256sum -c SHA256SUMS --ignore-missing\nminisign -Vm SHA256SUMS -P ${RELEASE_PUBLIC_KEY}\nminisign -Vm <file> -P ${RELEASE_PUBLIC_KEY}`}</Code>
        <Callout tone="note">
          <p>{t("web.download.verifyOk")}</p>
        </Callout>
      </Section>

      <Section id="warnings" eyebrow="First launch" title={t("web.download.warningsTitle")} lead={t("web.download.warningsIntro")}>
        <ul>
          <li>{t("web.download.warnWindows")}</li>
          <li>{t("web.download.warnMac")}</li>
          <li>{t("web.download.warnLinux")}</li>
          <li>{t("web.download.warnAndroid")}</li>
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
