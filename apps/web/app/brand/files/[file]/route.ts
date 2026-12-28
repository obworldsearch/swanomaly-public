// /brand/files/<name>: a logo of the media page, byte for byte as in the brand folder.
import { BRAND_FILES } from "@/lib/brand-files";

export async function GET(_: Request, { params }: { params: Promise<{ file: string }> }): Promise<Response> {
  const { file } = await params;
  const f = BRAND_FILES.find((x) => x.name === file);
  if (!f) return new Response("Not found\n", { status: 404, headers: { "content-type": "text/plain; charset=utf-8" } });
  return new Response(new Uint8Array(Buffer.from(f.base64, "base64")), {
    headers: { "content-type": f.name.endsWith(".svg") ? "image/svg+xml" : "image/png", "cache-control": "public, max-age=86400" },
  });
}
