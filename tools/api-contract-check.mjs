// Checks a running public API against its own description and against the file of this checkout: every GET route is called with
// real values taken from the chain, and each answer is compared with the schema (missing fields, wrong types, fields the schema
// does not name). No dependency.
//   node tools/api-contract-check.mjs [api=http://127.0.0.1:38550]
import { readFileSync } from "node:fs";

const API = (process.argv[2] ?? "http://127.0.0.1:38550").replace(/\/+$/, "");
const committed = JSON.parse(readFileSync(new URL("../crates/public-api/openapi.json", import.meta.url), "utf8"));
let failures = 0;
const notes = new Set();
const fail = (text) => {
  failures++;
  console.log(`FAIL  ${text}`);
};

const served = await (await fetch(`${API}/v1/openapi.json`)).json();
if (JSON.stringify(served) !== JSON.stringify(committed)) fail("the served description is not the file crates/public-api/openapi.json");

const deref = (s) => (s?.$ref ? deref(committed.components.schemas[s.$ref.split("/").at(-1)]) : s);
const typeOf = (v) => (v === null ? "null" : Array.isArray(v) ? "array" : Number.isInteger(v) ? "integer" : typeof v);

/** The problems of `value` under `schema`, as "path: text". */
function check(value, schema, path) {
  const s = deref(schema);
  if (!s) return [];
  const choices = s.oneOf ?? s.anyOf;
  if (choices) return choices.some((c) => check(value, c, path).length === 0) ? [] : [`${path}: matches none of the choices`];
  if (s.allOf) return s.allOf.flatMap((c) => check(value, c, path));
  const types = [s.type ?? []].flat();
  const t = typeOf(value);
  if (types.length && !types.includes(t) && !(t === "integer" && types.includes("number"))) return [`${path}: ${t}, the schema says ${types.join(" or ")}`];
  if (s.enum && !s.enum.includes(value)) return [`${path}: ${JSON.stringify(value)} is not in the listed values`];
  const out = [];
  if (t === "object" && s.properties) {
    for (const name of s.required ?? []) if (!(name in value)) out.push(`${path}.${name}: required and absent`);
    for (const [name, v] of Object.entries(value)) {
      if (s.properties[name]) out.push(...check(v, s.properties[name], `${path}.${name}`));
      else notes.add(`${path.replace(/\[\d+\]/g, "[]")}.${name}`);
    }
  }
  if (t === "array" && s.items) value.slice(0, 20).forEach((v, i) => out.push(...check(v, s.items, `${path}[${i}]`)));
  return out;
}

const get = async (path) => {
  const r = await fetch(API + path);
  return { status: r.status, body: await r.json().catch(() => undefined) };
};
const status = (await get("/v1/status")).body;
const latest = (await get("/v1/blocks?limit=20")).body;
let tx;
for (const b of latest) if (!tx && b.tx_count) tx = (await get(`/v1/blocks/${b.height}`)).body.transactions[0];
const address = latest[0].miner;
const table = (await get("/v1/ai")).body.models[0]?.table_id;
const values = { id: { "/v1/blocks/{id}": String(status.height), "/v1/tx/{id}": tx?.id }, address, table_id: table };

for (const [route, ops] of Object.entries(committed.paths)) {
  if (!ops.get || route === "/v1/stream" || route === "/v1/openapi.json") continue;
  let path = route.replace("{id}", values.id[route] ?? "").replace("{address}", values.address).replace("{table_id}", values.table_id ?? "");
  if (route === "/v1/proofs") path += `?from=${status.height}`;
  if (route === "/v1/tx/{id}" && !tx) {
    console.log(`SKIP  GET ${route}: no transaction in the last 20 blocks (run tools/exchange-demo.mts first)`);
    continue;
  }
  const r = await get(path);
  const schema = ops.get.responses["200"]?.content?.["application/json"]?.schema;
  if (r.status !== 200) fail(`GET ${route}: ${r.status} ${JSON.stringify(r.body)}`);
  else {
    const problems = check(r.body, schema, route);
    if (problems.length) problems.slice(0, 5).forEach(fail);
    else console.log(`OK    GET ${route}`);
  }
}
if (notes.size) console.log(`\nServed but not named by the schema:\n  ${[...notes].join("\n  ")}`);
console.log(failures === 0 ? "\nALL PASSED" : `\n${failures} FAILED`);
process.exit(failures === 0 ? 0 : 1);
