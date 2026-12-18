// The enterprise API as seen from the portal's server (ADR 0066). The browser never calls the API:
// every page and action runs on the server with the identity the client identity proxy put on the
// request (header or HttpOnly cookie), so tokens never reach page scripts.

import { cookies, headers } from "next/headers";

/** API origin inside the deployment (runtime variable: one build serves any deployment). */
function base(): string {
  return process.env.SWANOMALY_ENTERPRISE_API ?? "http://127.0.0.1:38600";
}

async function identity(): Promise<string | undefined> {
  const h = await headers();
  return h.get("x-swanomaly-identity") ?? (await cookies()).get("swanomaly_identity")?.value;
}

export type Result<T> = { ok: true; data: T } | { ok: false; status: number; detail: string };

async function call<T>(method: string, path: string, body?: unknown, idempotencyKey?: string): Promise<Result<T>> {
  const id = await identity();
  if (!id) return { ok: false, status: 401, detail: "Sign in through your organisation's single sign-on." };
  const init: RequestInit = {
    method,
    cache: "no-store",
    headers: {
      "x-swanomaly-identity": id,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...(idempotencyKey ? { "idempotency-key": idempotencyKey } : {}),
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  };
  let res: Response;
  try {
    res = await fetch(`${base()}${path}`, init);
  } catch {
    return { ok: false, status: 503, detail: "The enterprise API is unreachable. Try again shortly." };
  }
  if (!res.ok) {
    let detail = res.statusText;
    try {
      const p = (await res.json()) as { detail?: string };
      detail = p.detail ?? detail;
    } catch {
      // Keep the status text.
    }
    return { ok: false, status: res.status, detail };
  }
  return { ok: true, data: (await res.json()) as T };
}

/** GET a JSON resource. */
export function get<T>(path: string): Promise<Result<T>> {
  return call<T>("GET", path);
}

/** POST a JSON body (with an idempotency key for creations). */
export function post<T>(path: string, body: unknown, idempotencyKey?: string): Promise<Result<T>> {
  return call<T>("POST", path, body, idempotencyKey);
}

/** Proxies a binary download (report PDF, invoice CSV) with the caller's identity. */
export async function download(path: string): Promise<Response> {
  const id = await identity();
  if (!id) return new Response("Sign in first.", { status: 401 });
  const res = await fetch(`${base()}${path}`, { cache: "no-store", headers: { "x-swanomaly-identity": id } });
  return new Response(res.body, {
    status: res.status,
    headers: {
      "content-type": res.headers.get("content-type") ?? "application/octet-stream",
      "content-disposition": res.headers.get("content-disposition") ?? "attachment",
      "cache-control": "no-store",
    },
  });
}
