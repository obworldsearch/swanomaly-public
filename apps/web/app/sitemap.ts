// sitemap.xml: every public page of the site (the list lives in lib/site.ts, with a test that checks each one exists).
import type { MetadataRoute } from "next";

import { ALL_PATHS, siteOrigin } from "@/lib/site";

export const dynamic = "force-dynamic";

export default function sitemap(): MetadataRoute.Sitemap {
  const origin = siteOrigin();
  return ALL_PATHS.map((p) => ({ url: `${origin}${p === "/" ? "" : p}`, changeFrequency: p === "/" || p === "/status" ? "daily" : "monthly" }));
}
