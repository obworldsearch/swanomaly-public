// Audit log export (JSON Lines), proxied with the caller's identity.
import { download } from "@/lib/api";

export const dynamic = "force-dynamic";

export function GET(): Promise<Response> {
  return download("/v1/audit");
}
