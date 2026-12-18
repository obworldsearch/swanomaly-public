"use client";
// The Constellation is WebGL: its code is fetched, and its GL context created, only when the box is
// about to scroll into view. Until then a skeleton of the same size holds the place, so the landing
// page's main thread is not spent on a picture nobody has reached yet (§17.8, FQ-321).
import dynamic from "next/dynamic";
import { useEffect, useRef, useState } from "react";

import type { Star } from "@swanomaly/ui/constellation";

const Constellation = dynamic(() => import("@swanomaly/ui/constellation").then((m) => m.Constellation), {
  ssr: false,
  loading: () => <div role="status" className="constellation skeleton" aria-label="Loading the constellation" />,
});

export function ConstellationLazy({ stars, label }: { stars: Star[]; label?: string }) {
  const holder = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    const el = holder.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setNear(true);
      return;
    }
    const watch = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setNear(true);
          watch.disconnect();
        }
      },
      { rootMargin: "300px" },
    );
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return (
    <div ref={holder}>
      {near ? (
        <Constellation stars={stars} label={label} />
      ) : (
        <div role="status" className="constellation skeleton" aria-label="Loading the constellation" />
      )}
    </div>
  );
}
