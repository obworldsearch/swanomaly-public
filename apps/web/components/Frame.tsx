"use client";
// The frame around every page: the canvas of the 3D scenes stays in place while the pages change, and a block, an address or a star
// picked in a scene opens in the explorer.
import { useRouter } from "next/navigation";
import { type ReactNode, useCallback } from "react";

import { StageRoot } from "@swanomaly/ui/stage";

export function Frame({ explorer, children }: { explorer: string; children: ReactNode }) {
  const router = useRouter();
  const go = useCallback(
    (href: string) => {
      if (href.startsWith("/address/")) location.href = `${explorer}${href === "/address/" ? "/wallets" : href}`;
      else if (/^\/(block|research)\//.test(href)) location.href = `${explorer}${href}`;
      else router.push(href);
    },
    [router, explorer],
  );
  return <StageRoot navigate={go}>{children}</StageRoot>;
}
