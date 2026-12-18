// Network contribution (ADR 0107): counts for the whole network, the same on every block page, with no content. Shown only
// when the founder publishes them.
import { api } from "@/lib/api";
import { Chart } from "./Chart";
import { type CountKey, day, running } from "@/lib/contribution";

const COUNTS: { key: CountKey; label: string; note: string }[] = [
  { key: "shares_archived", label: "Shares archived", note: "The archive also holds winning blocks." },
  { key: "share_batches_used", label: "Share batches used for analysis", note: "Batches of archived shares an analysis started from." },
  { key: "candidates", label: "Candidates opened", note: "A candidate is not a discovery." },
  { key: "confirmed", label: "Confirmed discoveries", note: "Confirmed by the founder." },
];

const TONES = { shares_archived: 1, share_batches_used: 2, candidates: 3, confirmed: 4 } as const;
const whole = (n: number) => n.toLocaleString("en-US");

export async function ContributionPanel() {
  const c = await api()
    .contribution()
    .catch(() => null);
  return (
    <section aria-labelledby="contribution" className="card ex-contribution">
      <div className="card-head">
        <div>
          <h2 id="contribution" className="t-h2">
            Network contribution
          </h2>
          <p className="card-note">What mined shares have fed across the whole network. These counts are not about this block, and carry no content.</p>
        </div>
      </div>
      {c === null ? (
        <p className="ex-unknown">Unavailable: the API did not answer.</p>
      ) : !c.published ? (
        <p className="ex-unknown">Not published yet.</p>
      ) : (
        <>
          <ul className="ex-counts" role="list">
            {COUNTS.map(({ key, label, note }) => (
              <li key={key} className="ex-count">
                <h3 className="t-h3">{label}</h3>
                <p className="ex-count__fig">{whole(c[key])}</p>
                <Chart
                  kind="steps"
                  tone={TONES[key]}
                  label={`${label}, running total by day`}
                  points={running(c, key)}
                  xName="Day (UTC)"
                  yName="Total so far"
                  formatX={day}
                  formatY={whole}
                />
                <p className="card-note">{note}</p>
              </li>
            ))}
          </ul>
          <p className="card-note ex-count__asof">{c.as_of ? `Counts as of ${day(c.as_of)}.` : "Date of the counts unavailable."}</p>
        </>
      )}
    </section>
  );
}
