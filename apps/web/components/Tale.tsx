"use client";
// The scrolling story of a page. The sky is read once the page is quiet: nothing on the first screen needs it.
import { useEffect, useState } from "react";

import { type SceneStar, Story, type StoryProps } from "@swanomaly/ui/stage";

export function Tale(props: Omit<StoryProps, "stars">) {
  const [stars, setStars] = useState<SceneStar[]>([]);
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      fetch("/sky.json")
        .then((r) => (r.ok ? (r.json() as Promise<SceneStar[]>) : []))
        .then((s) => live && setStars(s))
        .catch(() => undefined);
    }, 1200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, []);
  return <Story {...props} stars={stars} />;
}
