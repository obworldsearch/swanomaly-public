// 404 (§17.2): a page that is not there. It says so once, and offers the places most people were looking for.
import { ButtonLink, PageHero } from "@/components/blocks";

const PLACES: ReadonlyArray<readonly [href: string, label: string]> = [
  ["/", "Home"],
  ["/how-it-works", "How it works"],
  ["/mine", "Mine"],
  ["/docs", "Documentation"],
  ["/contact", "Contact"],
];

export default function NotFound() {
  return (
    <PageHero over="Error 404" title="This page is not on the map" lead="It does not exist, or it moved. Here are the places most people are looking for." scene={{ kind: "bell" }}>
      {PLACES.map(([href, label], i) => (
        <ButtonLink key={href} href={href} variant={i ? "secondary" : "primary"}>
          {label}
        </ButtonLink>
      ))}
    </PageHero>
  );
}
