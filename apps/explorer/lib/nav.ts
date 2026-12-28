// The six sections of the explorer and the pages that belong to each: the bar, the phone tabs, the footer and the search read this.
export interface Section {
  href: string;
  label: string;
  /** Path of its icon in a 24 by 24 box. */
  icon: string;
  /** Paths that belong to it (first segment). */
  owns: readonly string[];
}

export const SECTIONS: readonly Section[] = [
  { href: "/", label: "Overview", owns: [""], icon: "M4 18c4 0 5-12 8-12s4 12 8 12" },
  { href: "/blocks", label: "Blocks", owns: ["blocks", "block", "tx", "network", "campaigns"], icon: "M12 3l8 4.500v9L12 21l-8-4.500v-9zM4 7.500l8 4.500 8-4.500M12 12v9" },
  { href: "/wallets", label: "Wallets", owns: ["wallets", "address", "supply"], icon: "M3.500 12a5.500 5.500 0 1 0 11 0a5.500 5.500 0 1 0-11 0M15.400 8a2.600 2.600 0 1 0 5.200 0a2.600 2.600 0 1 0-5.200 0M16.800 16.500a1.700 1.700 0 1 0 3.400 0a1.700 1.700 0 1 0-3.400 0" },
  { href: "/mining", label: "Mining", owns: ["mining", "miners", "tables"], icon: "M12 12a3 3 0 1 0-3-3M12 12a3 3 0 1 0 3 3M9 9c0-4 5-6 9-4M15 15c0 4-5 6-9 4" },
  { href: "/ai", label: "AI", owns: ["ai"], icon: "M3 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M3 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M11 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0M18.400 12a1.600 1.600 0 1 0 3.200 0a1.600 1.600 0 1 0-3.200 0M7 7l4.500 3.700M7 17l4.500-3.700M15 12h3.400" },
  { href: "/research", label: "Research", owns: ["research", "discoveries"], icon: "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M9.800 12a2.200 2.200 0 1 0 4.400 0a2.200 2.200 0 1 0-4.400 0M4 12h3M17 12h3" },
];

export function sectionOf(path: string): string | null {
  const first = path.split("/")[1] ?? "";
  return SECTIONS.find((s) => s.owns.includes(first))?.href ?? null;
}

/** The eight views of the research section. */
export const RESEARCH_TABS = [
  { href: "/research", label: "Overview" },
  { href: "/research/signals", label: "Star signals" },
  { href: "/research/results", label: "Results" },
  { href: "/discoveries", label: "Discoveries" },
  { href: "/research/forecasts", label: "Dated forecasts" },
  { href: "/research/participation", label: "Participation" },
  { href: "/research/sources", label: "Sources" },
  { href: "/research/method", label: "Method" },
] as const;
