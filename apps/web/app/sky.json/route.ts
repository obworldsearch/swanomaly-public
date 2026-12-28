// The stars of the research programme, for the 3D sky: read from the explorer by this server, because a page may only talk to its own site.
import { readStars } from "@/lib/chain";

export const dynamic = "force-dynamic";

export async function GET() {
  const stars = await readStars();
  return Response.json(stars ?? [], { headers: { "cache-control": stars ? "public, max-age=3600" : "no-store" } });
}
