// The signed showcase (ADR 0107): the one candidate the founder chose to show, with the case against it, drawn in the same bands as the
// rest of the discovery page. It exists only when a signed-off science file is attached, and it never calls a candidate a discovery.
import { Band } from "@swanomaly/ui/discovery";
import { Icon } from "@swanomaly/ui/components";
import { Plot } from "@swanomaly/ui/react";

import { CRITERIA, label, type Showcase, type SignOff } from "@/lib/science";

const number = (n: number) => n.toLocaleString("en-US", { maximumSignificantDigits: 4 });

export function DiscShowcase({ showcase: s, signOff }: { showcase: Showcase; signOff: SignOff }) {
  const badge = label(s);
  const confirmed = badge === "Confirmed";
  return (
    <Band
      id="showcase"
      tone="sunk"
      eyebrow="Shown on purpose"
      title={s.title}
      lead={s.summary}
    >
      <div className="dsc-show">
        <p className="dsc-show__badge">
          <Icon name={confirmed ? "shield-check" : "dash-circle"} size={20} />
          {badge}
        </p>
        <ul className="dsc-show__criteria" role="list" aria-label="The four proofs">
          {CRITERIA.map(([key, name]) => (
            <li key={key}>
              <strong>{s.criteria[key].passed ? "On record" : "Not on record"}</strong>
              <span>{name}</span>
              <span className="dsc-fine">{s.criteria[key].basis}</span>
            </li>
          ))}
        </ul>
        {s.charts.map((c) => (
          <figure key={c.title} className="dsc-show__card">
            <figcaption className="dsc-h3">{c.title}</figcaption>
            <Plot label={c.title} series={c.series} reference={c.reference ?? undefined} xName={c.x_label} yName={c.y_label} formatX={number} formatY={number} />
          </figure>
        ))}
        <div className="dsc-show__cols">
          <section className="dsc-show__card" aria-labelledby="show-for">
            <h3 className="dsc-h3" id="show-for">
              What supports it
            </h3>
            <ul>
              {s.supports.map((t) => (
                <li key={t}>{t}</li>
              ))}
            </ul>
          </section>
          <section className="dsc-show__card" aria-labelledby="show-against">
            <h3 className="dsc-h3" id="show-against">
              What argues against it
            </h3>
            <ul>
              {s.against.map((t) => (
                <li key={t}>{t}</li>
              ))}
            </ul>
          </section>
        </div>
        <section className="dsc-show__card" aria-labelledby="show-expert">
          <h3 className="dsc-h3" id="show-expert">
            Expert view
          </h3>
          {s.expert_view ? (
            <figure>
              <blockquote>{s.expert_view.text}</blockquote>
              <figcaption className="dsc-fine">{s.expert_view.by ?? "A domain expert, not named"}</figcaption>
            </figure>
          ) : (
            <p>No expert has given a view.</p>
          )}
        </section>
        <p className="dsc-fine">
          {confirmed ? "All four proofs are recorded as met." : "This is a candidate. It is not a discovery."} Text signed off on {signOff.date}.
        </p>
      </div>
    </Band>
  );
}
