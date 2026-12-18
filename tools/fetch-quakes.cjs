// Earthquake catalogues through the public FDSN event services (no account, no key): USGS ComCat (US public domain) and EMSC (CC BY 4.0).
// Founder's accord of 2026-12-04 (FQ-287). Each service refuses more than 20,000 events per request, so an interval that returns the
// maximum is split in two until every answer is complete. One CSV/text file per source and year in ../swanomaly-data/GEO-08/.
// Usage: node tools/fetch-quakes.cjs usgs <minmag> <firstYear> <lastYear>   |   node tools/fetch-quakes.cjs emsc <minmag> <firstYear> <lastYear>
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");
const [src, minmag, y0, y1] = process.argv.slice(2);
const LIMIT = 20000;
const root = path.join(__dirname, "..", "..", "swanomaly-data", "GEO-08");
fs.mkdirSync(root, { recursive: true });
const inv = path.join(root, "..", "inventory.tsv");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function url(a, b) {
  if (src === "usgs")
    return `https://earthquake.usgs.gov/fdsnws/event/1/query?format=csv&starttime=${a}&endtime=${b}&minmagnitude=${minmag}&orderby=time-asc&limit=${LIMIT}`;
  return `https://www.seismicportal.eu/fdsnws/event/1/query?format=text&starttime=${a}&endtime=${b}&minmag=${minmag}&orderby=time-asc&limit=${LIMIT}`;
}
async function get(u) {
  for (let i = 0; i < 5; i++) {
    const r = await fetch(u, { headers: { "User-Agent": "swanomaly-research-download" } });
    if (r.status === 204) return "";
    if (r.ok) return await r.text();
    if (r.status === 400 || r.status === 404) throw new Error("HTTP " + r.status + " " + u);
    await sleep(3000 * (i + 1));
  }
  throw new Error("failed " + u);
}
const iso = (t) => new Date(t).toISOString().slice(0, 19);
async function interval(t0, t1, out) {
  const text = await get(url(iso(t0), iso(t1)));
  const lines = text.split("\n").filter((l) => l.length);
  const rows = lines.slice(1);
  if (rows.length >= LIMIT && t1 - t0 > 1000) {
    const mid = Math.floor((t0 + t1) / 2);
    await interval(t0, mid, out);
    await interval(mid, t1, out);
    return;
  }
  if (!out.header && lines.length) out.header = lines[0];
  for (const r of rows) out.rows.push(r);
  await sleep(300);
}
(async () => {
  for (let y = Number(y0); y <= Number(y1); y++) {
    const name = `${src}-m${minmag}-${y}.${src === "usgs" ? "csv" : "txt"}`;
    const dest = path.join(root, name);
    if (fs.existsSync(dest)) continue;
    const out = { header: "", rows: [] };
    await interval(Date.UTC(y, 0, 1), Date.UTC(y + 1, 0, 1), out);
    // a split can repeat an event on the cut: keep the first of each identical line
    const seen = new Set();
    const rows = out.rows.filter((r) => (seen.has(r) ? false : (seen.add(r), true)));
    const body = [out.header, ...rows].join("\n") + "\n";
    fs.writeFileSync(dest, body);
    const sum = crypto.createHash("sha256").update(body).digest("hex");
    fs.appendFileSync(inv, ["GEO-08", name, new Date().toISOString().slice(0, 10), Buffer.byteLength(body), sum, url("…", "…").split("?")[0] + " (" + rows.length + " events)"].join("\t") + "\n");
    console.log(name, rows.length, "events");
  }
})().catch((e) => {
  console.error(String(e));
  process.exit(1);
});
