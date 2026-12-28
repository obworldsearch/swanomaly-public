// The searched stars, for the 3D sky: position, whether a known object was found again there, star number.
import { sky } from "@/lib/research";

export const dynamic = "force-dynamic";

export async function GET(): Promise<Response> {
  const stars = await sky();
  return stars ? Response.json(stars, { headers: { "cache-control": "public, max-age=1800" } }) : new Response(null, { status: 503 });
}
