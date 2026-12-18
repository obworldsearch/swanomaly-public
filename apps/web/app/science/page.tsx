// Science (ADR 0107): the one showcase candidate the founder chose, once the founder signed off its
// exact text. Until then this page does not exist (404), and nothing links to it.
import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { Plot } from "@swanomaly/ui/react";

import { CRITERIA, label, loadScience } from "@/lib/science";

export const dynamic = "force-dynamic";

export function generateMetadata(): Metadata {
  // A hidden page has the same head as any missing page.
  return loadScience() ? { title: "Science", robots: { index: false, follow: false } } : {};
}

const number = (n: number) => n.toLocaleString("en-US", { maximumSignificantDigits: 4 });

export default function Science() {
  const science = loadScience();
  if (!science) notFound();
  const s = science.showcase;
  if (!s) {
    return (
      <article className="prose-page">
        <h1>Science</h1>
        <p>No candidate is shown.</p>
      </article>
    );
  }
  const badge = label(s);
  return (
    <article className="mx-auto flex max-w-[960px] flex-col gap-32">
      <header className="flex flex-col gap-12">
        <p className="caps text-text-secondary">Science · rare-scenario exploration</p>
        <h1 className="font-display text-36">{s.title}</h1>
        <p>
          <span className="inline-block rounded-sm border border-accent px-12 py-4 text-14 font-bold">{badge}</span>
        </p>
        <p className="text-16">{s.summary}</p>
      </header>

      <section aria-labelledby="criteria" className="flex flex-col gap-12">
        <h2 id="criteria" className="font-display text-22">
          The four criteria
        </h2>
        <ul className="grid grid-cols-1 gap-12 sm:grid-cols-2">
          {CRITERIA.map(([key, name]) => (
            <li key={key} className="rounded-md border border-hairline bg-surface p-12">
              <p className="text-14 font-bold">{s.criteria[key].passed ? "Met" : "Not met"}</p>
              <p className="text-14">{name}</p>
              <p className="mt-4 text-12 text-text-secondary">{s.criteria[key].basis}</p>
            </li>
          ))}
        </ul>
      </section>

      <section aria-label="Charts" className="flex flex-col gap-24">
        {s.charts.map((c) => (
          <div key={c.title} className="rounded-lg border border-hairline bg-surface p-16">
            <h2 className="mb-12 font-display text-22">{c.title}</h2>
            <Plot
              label={c.title}
              series={c.series}
              reference={c.reference ?? undefined}
              xName={c.x_label}
              yName={c.y_label}
              formatX={number}
              formatY={number}
            />
          </div>
        ))}
      </section>

      <div className="grid grid-cols-1 gap-24 md:grid-cols-2">
        <Arguments id="supports" title="What supports it" items={s.supports} />
        <Arguments id="against" title="What argues against it" items={s.against} />
      </div>

      <section aria-labelledby="expert" className="rounded-lg border border-hairline bg-surface p-16">
        <h2 id="expert" className="mb-8 font-display text-22">
          Expert view
        </h2>
        {s.expert_view ? (
          <figure>
            <blockquote className="text-16">{s.expert_view.text}</blockquote>
            <figcaption className="mt-8 text-12 text-text-secondary">
              {s.expert_view.by ?? "A domain expert, not named"}
            </figcaption>
          </figure>
        ) : (
          <p className="text-14">No expert has given a view.</p>
        )}
      </section>

      <p className="notice">
        {badge === "Confirmed" ? "All four criteria are recorded as met." : "This is a candidate. It is not a discovery."}{" "}
        {/* No signer is named: the fingerprint does not prove who signed (ADR 0107). */}
        Text signed off on {science.signOff.date}.
      </p>
    </article>
  );
}

function Arguments({ id, title, items }: { id: string; title: string; items: string[] }) {
  return (
    <section aria-labelledby={id} className="rounded-lg border border-hairline bg-surface p-16">
      <h2 id={id} className="mb-8 font-display text-22">
        {title}
      </h2>
      <ul className="flex list-disc flex-col gap-8 pl-16 text-14">
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
    </section>
  );
}
