// Breadcrumb trail with client-side links (the component library's Breadcrumb uses plain anchors).
import Link from "next/link";

import { Icon } from "@swanomaly/ui/components";

export interface Crumb {
  label: string;
  href?: string;
}

export function Crumbs({ items }: { items: readonly Crumb[] }) {
  return (
    <nav aria-label="Breadcrumb" className="ex-crumbs">
      <ol>
        {items.map((c, i) => {
          const last = i === items.length - 1;
          return (
            <li key={`${i}-${c.label}`}>
              {last || !c.href ? <span aria-current={last ? "page" : undefined}>{c.label}</span> : <Link href={c.href}>{c.label}</Link>}
              {last ? null : <Icon name="chevron-right" size={16} />}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
