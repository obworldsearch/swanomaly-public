"use client";
// The Windows / Linux / HiveOS tabs of the mining guide. The server picks the first tab from the browser's
// User-Agent; the tabs themselves are the component library's (arrow keys, Home and End). A link such as
// /mine#windows opens its tab and scrolls to it, and picking a tab writes it into the address so the view can be shared.
import { useEffect, useRef, useState } from "react";

import { Tabs, type TabItem } from "@swanomaly/ui/components";

export type OsId = "windows" | "linux" | "hiveos";
const IDS: readonly OsId[] = ["windows", "linux", "hiveos"];

export function OsTabs({ items, initial }: { items: readonly TabItem[]; initial: OsId }) {
  const [value, setValue] = useState<OsId>(initial);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const fromHash = (scroll: boolean) => {
      const id = location.hash.slice(1) as OsId;
      if (!IDS.includes(id)) return;
      setValue(id);
      if (scroll) requestAnimationFrame(() => box.current?.scrollIntoView({ block: "start" }));
    };
    fromHash(true);
    const onHash = () => fromHash(true);
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  return (
    <div ref={box} className="os-tabs" id="platform">
      <Tabs
        label="Operating system"
        items={items}
        value={value}
        onValueChange={(id) => {
          setValue(id as OsId);
          history.replaceState(null, "", `#${id}`);
        }}
      />
    </div>
  );
}
