// The top of a page of figures: a band of sky with the title over it, and where the page stands.
import type { ReactNode } from "react";

import { Stage } from "@swanomaly/ui/stage";

import { type Crumb, Crumbs } from "./Crumbs";

export function PageHead({ crumbs, title, lede, over, children }: { crumbs?: readonly Crumb[]; title: ReactNode; lede?: ReactNode; /** A short line above the title. */ over?: ReactNode; children?: ReactNode }) {
  return (
    <Stage scene={{ kind: "haze" }} size="band">
      {crumbs ? <Crumbs items={crumbs} /> : null}
      {over ? <p className="v-over">{over}</p> : null}
      <h1 className="v-h1 is-md">{title}</h1>
      {lede ? <p className="v-lede">{lede}</p> : null}
      {children}
    </Stage>
  );
}
