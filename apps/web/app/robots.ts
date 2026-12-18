// robots.txt: closed to every crawler until the founder switches indexing on (SWANOMALY_ALLOW_INDEX=1).
import type { MetadataRoute } from "next";

import { indexingAllowed, siteOrigin } from "@/lib/site";

export const dynamic = "force-dynamic";

export default function robots(): MetadataRoute.Robots {
  if (!indexingAllowed()) return { rules: { userAgent: "*", disallow: "/" } };
  return { rules: { userAgent: "*", allow: "/", disallow: ["/packages/"] }, sitemap: `${siteOrigin()}/sitemap.xml` };
}
