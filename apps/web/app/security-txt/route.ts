// /.well-known/security.txt (RFC 9116), served through a rewrite in next.config.ts. The Contact line appears only
// when a security address is set (lib/contact.ts); with none, the file points to the security page, which is honest.
import { reach } from "@/lib/contact";
import { siteOrigin } from "@/lib/site";

export const dynamic = "force-dynamic";

export function GET(): Response {
  const to = reach("security");
  const origin = siteOrigin();
  const expires = new Date(Date.now() + 180 * 24 * 3600 * 1000).toISOString();
  const lines = [
    to ? `Contact: mailto:${to}` : `Contact: ${origin}/security`,
    `Expires: ${expires}`,
    "Preferred-Languages: en",
    `Canonical: ${origin}/.well-known/security.txt`,
    `Policy: ${origin}/security`,
  ];
  return new Response(`${lines.join("\n")}\n`, { headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=3600" } });
}
