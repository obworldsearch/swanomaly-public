// 404 (§17.2): a page that is not there. It says so once, and offers the places most people were looking for.
import Link from "next/link";

import { Icon } from "@swanomaly/ui/components";

import { PageArt } from "@/components/PageArt";

const PLACES: ReadonlyArray<readonly [href: string, label: string]> = [
  ["/", "Home"],
  ["/how-it-works", "How it works"],
  ["/testnet", "The public testnet"],
  ["/mine", "Mine"],
  ["/docs", "Documentation"],
  ["/contact", "Contact"],
];

export default function NotFound() {
  return (
    <section className="state-page phero grain vignette" aria-labelledby="nf-title">
      <PageArt seed={404} />
      <div className="wrap phero-inner">
        <p className="state-code">Error 404</p>
        <h1 id="nf-title" className="t-page">
          This page is not on the map
        </h1>
        <p className="t-lead">It does not exist, or it moved. Here are the places most people are looking for.</p>
        <ul className="state-links" role="list">
          {PLACES.map(([href, label]) => (
            <li key={href}>
              <Link href={href}>
                {label}
                <Icon name="arrow-right" size={16} />
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
