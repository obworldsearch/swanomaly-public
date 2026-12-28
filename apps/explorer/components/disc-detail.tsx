// The record of one confirmed discovery. A server component: every value is read from the founder-signed ledger entry, nothing is
// computed that the file does not state, and the signature check shown is the one this server just made on the file.
import Link from "next/link";
import type { ReactNode } from "react";

import { Badge, Hash, Icon, ProofStatus } from "@swanomaly/ui/components";
import { CAVEAT, CRITERIA, SIGN_TAG, type DiscoveryEntry } from "@swanomaly/ui/discovery";
import type { VerifiedLedger } from "@swanomaly/ui/discovery/verify";
import { Seal } from "@swanomaly/ui/react";

import { Draw } from "@/components/Draw";
import { Crumbs } from "@/components/Crumbs";
import { famClass } from "@/lib/activity";
import { figure } from "@/lib/format";

import "./disc-detail.css";

const num = (n: number) => n.toLocaleString("en-US", { maximumSignificantDigits: 6 });

function Row({ k, children }: { k: string; children: ReactNode }) {
  return (
    <div>
      <dt>{k}</dt>
      <dd>{children}</dd>
    </div>
  );
}
const Passed = ({ record }: { record: string }) => (
  <span className="dd-pass">
    <ProofStatus status="verified" label="Passed" size="sm" />
    <span className="dd-pass__rec">{record}</span>
  </span>
);
const Yes = () => <ProofStatus status="verified" label="Yes" size="sm" />;

function Proof({ letter, title, children }: { letter: string; title: string; children: ReactNode }) {
  return (
    <article className="dd-card dd-proof" aria-labelledby={`proof-${letter}`}>
      <header className="dd-proof__head">
        <span className="dd-proof__letter" aria-hidden="true">
          {letter}
        </span>
        <div>
          <p className="dsc-eyebrow">Proof {letter}</p>
          <h3 className="dsc-h3" id={`proof-${letter}`}>
            {title}
          </h3>
        </div>
        <ProofStatus status="verified" label="On record" />
      </header>
      {children}
    </article>
  );
}

/** The estimate against its baseline, on one axis. The whisker is the interval the founder's file states. */
export function IntervalPlot({ e }: { e: DiscoveryEntry["estimator"] }) {
  const lo = Math.min(e.low, e.baseline);
  const hi = Math.max(e.high, e.baseline);
  const pad = (hi - lo || Math.abs(hi) || 1) * 0.18;
  const a = lo - pad;
  const b = hi + pad;
  const x = (v: number) => 20 + ((v - a) / (b - a)) * 760;
  return (
    <Draw
      className="dd-plot"
      box="0 0 800 96"
      stretch={false}
      label={`${e.quantity}: estimate ${num(e.estimate)} ${e.unit}, ${e.level} interval ${num(e.low)} to ${num(e.high)}, against ${e.baseline_name} at ${num(e.baseline)}.`}
      shapes={[
        ["line", { className: "dd-plot__axis", x1: 20, x2: 780, y1: 70, y2: 70 }],
        ["line", { className: "dd-plot__base", x1: x(e.baseline), x2: x(e.baseline), y1: 10, y2: 70 }],
        ["line", { className: "dd-plot__whisker", x1: x(e.low), x2: x(e.high), y1: 40, y2: 40 }],
        ["line", { className: "dd-plot__cap", x1: x(e.low), x2: x(e.low), y1: 30, y2: 50 }],
        ["line", { className: "dd-plot__cap", x1: x(e.high), x2: x(e.high), y1: 30, y2: 50 }],
        ["circle", { className: "dd-plot__est", cx: x(e.estimate), cy: 40, r: 9 }],
      ]}
    />
  );
}

export function DiscoveryDetail({ entry: e, verified }: { entry: DiscoveryEntry; verified: VerifiedLedger }) {
  const p = e.proofs;
  return (
    <div className="dsc dd">
      <div className="dsc-wrap dd-wrap">
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Discoveries", href: "/discoveries" }, { label: `#${e.number}` }]} />

        {verified.fixture ? (
          <p className="dd-fixture" role="note">
            <Icon name="alert" size={20} />
            <span>
              <strong>FIXTURE.</strong> This record is test data made for screenshots and tests. It is not a finding and nothing in it is true of the world.
            </span>
          </p>
        ) : null}

        <header className="dd-head">
          <div className="dd-head__text">
            <p className="dsc-eyebrow">Swanomaly Discovery #{e.number}</p>
            <h1 className="dd-title">{e.title}</h1>
            <p className="dsc-lead">{e.summary}</p>
            <div className="dd-badges">
              <Badge tone="success" icon="shield-check">
                Confirmed by the founder
              </Badge>
              <Badge tone="neutral">All four proofs on record</Badge>
            </div>
          </div>
          <div className="dd-head__seal">
            <Seal hash={e.block.hash} height={e.block.height} tableId={e.table.id} size={220} />
            <p className="dsc-fine">The seal of the winning block it started from.</p>
          </div>
        </header>

        <section aria-labelledby="dd-origin" className="dd-sec">
          <h2 className="dsc-h2" id="dd-origin">
            Where it came from
          </h2>
          <dl className="dd-prov">
            <Row k="Table">
              <Link href={`/tables/${e.table.code}`} className={`fchip ${famClass(e.table.id)}`}>
                <code>{e.table.code}</code>
              </Link>{" "}
              <span className="t-muted">version {e.table.version}</span>
            </Row>
            <Row k="Winning block">
              <Link href={`/block/${e.block.height}`}>Block {figure(e.block.height)}</Link>
              <Hash value={e.block.hash} kind="block" href={`/block/${e.block.height}`} />
            </Row>
            <Row k="Confirmed on">
              <time dateTime={e.confirmed_on}>{e.confirmed_on}</time>
            </Row>
          </dl>
          <p className="dsc-fine">The block is public: anyone can replay its winning attempt and check that it is what the record starts from.</p>
        </section>

        <section aria-labelledby="dd-result" className="dd-sec">
          <h2 className="dsc-h2" id="dd-result">
            What was measured
          </h2>
          <div className="dd-card dd-result">
            <p className="dsc-label">{e.estimator.quantity}</p>
            <p className="dd-figure">
              {num(e.estimator.estimate)} <span>{e.estimator.unit}</span>
            </p>
            <IntervalPlot e={e.estimator} />
            <dl className="dd-rows dd-rows--tight">
              <Row k="Estimate">
                {num(e.estimator.estimate)} {e.estimator.unit}
              </Row>
              <Row k={`Interval (${e.estimator.level})`}>
                {num(e.estimator.low)} to {num(e.estimator.high)} {e.estimator.unit}
              </Row>
              <Row k={e.estimator.baseline_name}>
                {num(e.estimator.baseline)} {e.estimator.unit}
              </Row>
              <Row k="Estimator">{e.estimator.method}</Row>
            </dl>
          </div>
        </section>

        <section aria-labelledby="dd-proofs" className="dd-sec">
          <h2 className="dsc-h2" id="dd-proofs">
            The four proofs
          </h2>
          <div className="dd-proofs">
            <Proof letter="a" title={CRITERIA[0]!.name}>
              <dl className="dd-rows">
                <Row k="Signed table document">{p.plausible.signed_tdd}</Row>
                <Row k="Known cases">
                  <Passed record={p.plausible.known_cases.record} />
                </Row>
                <Row k="Real-data check">
                  <Passed record={p.plausible.real_data_check.record} />
                </Row>
                <Row k="Model limits">
                  <Passed record={p.plausible.model_limits.record} />
                </Row>
              </dl>
            </Proof>
            <Proof letter="b" title={CRITERIA[1]!.name}>
              <p className="dsc-fine">Not found in the {p.novel.searched.length === 1 ? "source" : `${p.novel.searched.length} sources`} listed. This says nothing about sources not listed.</p>
              <ul className="dd-sources" role="list">
                {p.novel.searched.map((s) => (
                  <li key={`${s.source}-${s.version_or_doi}`}>
                    <h4 className="dd-source__name">{s.source}</h4>
                    <dl className="dd-rows dd-rows--tight">
                      <Row k="Version or DOI">{s.version_or_doi}</Row>
                      <Row k="Licence">{s.licence}</Row>
                      <Row k="Query">{s.query}</Row>
                      <Row k="Searched on">
                        <time dateTime={s.date}>{s.date}</time>
                      </Row>
                      <Row k="Prior record found">No</Row>
                      <Row k="Result">{s.result}</Row>
                    </dl>
                  </li>
                ))}
              </ul>
            </Proof>
            <Proof letter="c" title={CRITERIA[2]!.name}>
              <dl className="dd-rows">
                <Row k="Bit-exact regeneration">
                  <Passed record={p.reproduced.bit_exact.record} />
                </Row>
                <Row k="Second implementation">{p.reproduced.second_implementation.name}</Row>
                <Row k="Shares no stepping code">
                  <Yes />
                </Row>
                <Row k="Time step">{p.reproduced.second_implementation.time_step}</Row>
                <Row k="Same kind of event">
                  <Yes />
                </Row>
                <Row k="Run record">{p.reproduced.second_implementation.record}</Row>
              </dl>
            </Proof>
            <Proof letter="d" title={CRITERIA[3]!.name}>
              <dl className="dd-rows">
                <Row k="Expert">{p.expert.name}</Row>
                <Row k="Competence">{p.expert.competence}</Row>
                <Row k="Outside the project">
                  <Yes />
                </Row>
                <Row k="Written agreement">{p.expert.agreement}</Row>
                <Row k="Statement dated">
                  <time dateTime={p.expert.date}>{p.expert.date}</time>
                </Row>
                <Row k="Statement kept">{p.expert.statement_kept}</Row>
                <Row k="Statement SHA-256">
                  <Hash value={p.expert.statement_sha256} kind="hash" head={12} tail={10} />
                </Row>
                <Row k="The statement confirms">
                  <Yes />
                </Row>
              </dl>
            </Proof>
          </div>
        </section>

        <section aria-labelledby="dd-real" className="dd-sec">
          <h2 className="dsc-h2" id="dd-real">
            The real-data test
          </h2>
          <div className="dd-card">
            <dl className="dd-rows">
              <Row k="Data">{e.real_data_test.dataset}</Row>
              <Row k="Written before the test">
                <Yes />
              </Row>
              <Row k="The pass line">{e.real_data_test.rule}</Row>
              <Row k="Result">{e.real_data_test.result}</Row>
              <Row k="Passed">
                <Passed record={e.real_data_test.record} />
              </Row>
            </dl>
          </div>
        </section>

        <section aria-labelledby="dd-sign" className="dd-sec">
          <h2 className="dsc-h2" id="dd-sign">
            The founder&apos;s signature check
          </h2>
          <div className="dd-card dd-sign">
            <p className="dd-sign__line">
              <ProofStatus status="verified" label={`${verified.signers.length} of ${verified.signers.length} founder signatures valid`} />
              <span className="t-muted">Checked by this server when this page was loaded, against the founder keys it is configured with.</span>
            </p>
            <dl className="dd-rows">
              {verified.signers.map((s, i) => (
                <Row k={`Founder key ${i + 1}`} key={s.key}>
                  <Hash value={s.key} kind="hash" head={10} tail={8} />
                </Row>
              ))}
              <Row k="What they signed">
                <Hash value={verified.digest} kind="hash" head={12} tail={10} />
              </Row>
              <Row k="Ledger issued on">
                <time dateTime={verified.ledger.issued}>{verified.ledger.issued}</time>
              </Row>
            </dl>
            <details className="dd-how">
              <summary>Check it yourself</summary>
              <ol>
                <li>
                  Download <a href="/discoveries/ledger.json">the signed ledger</a>. It holds this record, the other records, and the signature lines.
                </li>
                <li>
                  Take the <code>ledger</code> object, sort every object&apos;s keys, and write it as compact JSON. Put the line <code>{SIGN_TAG}</code> and a line break before it. Take the SHA-256 of that text: it is the value above.
                </li>
                <li>
                  Each signature line is <code>public key : signature</code>, in hex. Check each with Ed25519 over those 32 bytes, and check that both public keys are the founder keys published for the network. Changing one character of the record breaks both.
                </li>
              </ol>
            </details>
          </div>
        </section>

        <section aria-labelledby="dd-limits" className="dd-sec">
          <h2 className="dsc-h2" id="dd-limits">
            Limits, and what was not checked
          </h2>
          <div className="dd-cols">
            <div className="dd-card">
              <h3 className="dsc-h3">What it does not show</h3>
              <ul className="dsc-list">
                {e.limits.map((t) => (
                  <li key={t}>{t}</li>
                ))}
              </ul>
            </div>
            <div className="dd-card">
              <h3 className="dsc-h3">What was not checked</h3>
              <ul className="dsc-list">
                {e.not_checked.map((t) => (
                  <li key={t}>{t}</li>
                ))}
              </ul>
            </div>
          </div>
          <p className="dsc-fine">{CAVEAT} It is stated about the table&apos;s model, and it forecasts nothing.</p>
          <p>
            <Link href="/discoveries" className="dd-back">
              <Icon name="arrow-left" size={16} /> All discoveries
            </Link>
          </p>
        </section>
      </div>
    </div>
  );
}
