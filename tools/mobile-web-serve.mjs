// Development only (ADR 0044): serves the mobile app's web export and forwards /v1/* to the public
// API, so the browser preview talks to one origin. Never deployed.
//
//   node tools/mobile-web-serve.mjs <dist dir> <port> <api origin>
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer, request } from "node:http";
import { extname, join, normalize } from "node:path";

const [dist, port = "3400", apiOrigin = "http://127.0.0.1:38550"] = process.argv.slice(2);
if (!dist) {
  console.error("usage: mobile-web-serve.mjs <dist dir> <port> <api origin>");
  process.exit(2);
}
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".png": "image/png", ".svg": "image/svg+xml", ".ttf": "font/ttf", ".woff2": "font/woff2", ".css": "text/css" };
const api = new URL(apiOrigin);

createServer((req, res) => {
  const url = new URL(req.url ?? "/", "http://x");
  if (url.pathname.startsWith("/v1/")) {
    const up = request({ host: api.hostname, port: api.port, path: url.pathname + url.search, method: req.method, headers: { "content-type": req.headers["content-type"] ?? "application/json" } }, (r) => {
      res.writeHead(r.statusCode ?? 502, { "content-type": r.headers["content-type"] ?? "application/json" });
      r.pipe(res);
    });
    up.on("error", () => {
      res.writeHead(502, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: "the network is unreachable" }));
    });
    req.pipe(up);
    return;
  }
  const path = normalize(join(dist, decodeURIComponent(url.pathname)));
  const file = path.startsWith(normalize(dist)) && existsSync(path) && statSync(path).isFile() ? path : join(dist, "index.html");
  res.writeHead(200, {
    "content-type": TYPES[extname(file)] ?? "application/octet-stream",
    "content-security-policy": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
  });
  createReadStream(file)
    .on("error", () => res.end())
    .pipe(res);
}).listen(Number(port), "0.0.0.0", () => console.log(`mobile web preview on :${port}`));
