// Invoice CSV export, proxied with the caller's identity.
import { segment } from "@/lib/path";
import { download } from "@/lib/api";

export const dynamic = "force-dynamic";

export async function GET(_req: Request, { params }: { params: Promise<{ id: string }> }): Promise<Response> {
  const { id } = await params;
  return download(`/v1/billing/invoices/${segment(id)}/csv`);
}
