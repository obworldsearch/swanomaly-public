// Small server components shared by the portal screens.
import type { ReactNode } from "react";

/** A screen title with an optional introduction. */
export function Title({ children, intro }: { children: ReactNode; intro?: ReactNode }) {
  return (
    <div className="mb-16">
      <h1 className="font-display text-28 font-semibold">{children}</h1>
      {intro ? <p className="mt-4 max-w-[80ch] text-14 text-text-secondary">{intro}</p> : null}
    </div>
  );
}

/** A section heading. */
export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-24">
      <h2 className="mb-8 font-display text-22 font-semibold">{title}</h2>
      {children}
    </section>
  );
}

/** An API failure, in plain English (sign-in, permission, quota, outage). */
export function Problem({ status, detail }: { status: number; detail: string }) {
  const lead =
    status === 401
      ? "You are not signed in."
      : status === 403
        ? "Your role does not allow this."
        : status === 429
          ? "A limit of your plan was reached."
          : status === 404
            ? "Not found."
            : "Something went wrong.";
  return (
    <div role="alert" className="mb-16 rounded-sm border border-hairline bg-surface p-12 text-14">
      <strong>{lead}</strong> {detail}
    </div>
  );
}

/** A ledger table; renders an empty state when there are no rows. */
export function Ledger({ head, rows, empty }: { head: string[]; rows: ReactNode[][]; empty: string }) {
  if (rows.length === 0) return <p className="text-14 text-text-secondary">{empty}</p>;
  return (
    <div className="overflow-x-auto">
      <table className="ledger text-14">
        <thead>
          <tr>
            {head.map((h) => (
              <th key={h} scope="col">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              {r.map((c, j) => (
                <td key={j}>{c}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** A notice from a completed form action (`?done=` or `?error=` in the URL, plain text only). */
export function Notice({ done, error }: { done?: string | undefined; error?: string | undefined }) {
  if (error) return <Problem status={400} detail={error} />;
  if (!done) return null;
  return (
    <p role="status" className="mb-16 rounded-sm border border-hairline p-12 text-14">
      {done}
    </p>
  );
}
