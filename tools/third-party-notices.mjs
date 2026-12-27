#!/usr/bin/env node
// Writes LICENSE and THIRD-PARTY-NOTICES.txt for a binary package, from what the build locks: cargo metadata (Cargo.lock) and the
// node_modules of the application (pnpm-lock.yaml). Run by the packaging scripts at packaging time, so the notices follow the
// dependencies; no copy is checked in.
//
//   node tools/third-party-notices.mjs <out dir> --target <triple> --cargo <package>[,<package>...] [--features <list>] [--npm <app dir>]
//
// It stops with an error when a component has neither a licence field nor a licence file, or when a standard licence text it needs
// is not on the build computer.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const fail = (message) => {
  console.error(`third-party notices: ${message}`);
  process.exit(1);
};
const [out, ...rest] = process.argv.slice(2);
const options = {};
for (let i = 0; i < rest.length; i += 2) options[rest[i].replace(/^--/, "")] = rest[i + 1];
const { target, cargo, features, npm } = options;
if (!out || !target || !cargo) fail("usage: <out dir> --target <triple> --cargo <package,...> [--npm <app dir>]");

const LICENCE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright|patents|ofl)([-._].*)?$/i;
const NOT_A_TEXT = /\.(rs|c|h|cc|cpp|py|js|ts|json|toml|ya?ml|sh)$/i;
const read = (file) =>
  readFileSync(file, "utf8")
    .replace(/\r\n?/g, "\n")
    .replace(/[ \t]+$/gm, "")
    .trim();

/** The licence and notice files of a component: at its root and, for bundled C and C++ sources, a few folders down. */
function licenceFiles(dir, depth) {
  const found = [];
  for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
    const path = join(dir, entry.name);
    if (entry.isFile() && LICENCE_FILE.test(entry.name) && !NOT_A_TEXT.test(entry.name)) found.push(path);
    else if (entry.isDirectory() && depth > 0 && !["node_modules", "target"].includes(entry.name)) found.push(...licenceFiles(path, depth - 1));
    else if (entry.isDirectory() && LICENCE_FILE.test(entry.name)) found.push(...licenceFiles(path, 0));
  }
  return found;
}

// ---- Rust: every crate the named packages link or build with, for this target. ----
const meta = JSON.parse(
  // The features of the build, so that the crates they add are listed too.
  execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", target, ...(features ? ["--features", features] : [])], { cwd: root, maxBuffer: 1 << 29 }),
);
const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const queue = cargo.split(",").map((name) => {
  const found = meta.packages.find((p) => p.name === name && meta.workspace_members.includes(p.id));
  return found ? found.id : fail(`${name} is not a package of this workspace`);
});
const seen = new Set(queue);
while (queue.length > 0) {
  for (const dep of nodes.get(queue.pop()).deps) {
    if (seen.has(dep.pkg) || !dep.dep_kinds.some((k) => k.kind === null || k.kind === "build")) continue;
    seen.add(dep.pkg);
    queue.push(dep.pkg);
  }
}
const components = [];
for (const id of seen) {
  const p = byId.get(id);
  if (p.source === null) continue; // our own crates
  const dir = dirname(p.manifest_path);
  const files = licenceFiles(dir, 3);
  if (p.license_file && existsSync(join(dir, p.license_file)) && !files.includes(join(dir, p.license_file))) files.push(join(dir, p.license_file));
  components.push({ name: `${p.name} ${p.version}`, kind: "Rust crate", licence: p.license ?? "", authors: p.authors.join(", "), files, dir });
}

// ---- JavaScript: what the application's interface is built from. ----
if (npm) {
  const manifest = (dir) => JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  const locate = (name, from) => {
    for (let d = from; ; d = dirname(d)) {
      const candidate = join(d, "node_modules", name);
      if (existsSync(join(candidate, "package.json"))) return realpathSync(candidate);
      if (dirname(d) === d) return null;
    }
  };
  const start = realpathSync(join(root, npm));
  const visited = new Set();
  const walk = (dir) => {
    if (visited.has(dir)) return;
    visited.add(dir);
    const pkg = manifest(dir);
    const ours = !dir.split(sep).includes("node_modules");
    const wanted = { ...pkg.dependencies, ...pkg.optionalDependencies, ...pkg.peerDependencies };
    // Our own libraries may be listed as development dependencies and still be bundled into the interface.
    if (ours) for (const [name, range] of Object.entries(pkg.devDependencies ?? {})) if (range.startsWith("workspace:")) wanted[name] = range;
    for (const name of Object.keys(wanted)) {
      const next = locate(name, dir);
      if (next) walk(next);
      else if (pkg.dependencies?.[name]) fail(`${name}, needed by ${pkg.name}, is not installed (pnpm install --frozen-lockfile)`);
    }
    // The style sheet the build emits holds Tailwind's own base styles, although Tailwind is a development tool.
    if (ours && pkg.devDependencies?.["@tailwindcss/vite"]) {
      const plugin = locate("@tailwindcss/vite", dir);
      const tailwind = plugin && locate("tailwindcss", plugin);
      if (tailwind) walk(tailwind);
    }
  };
  walk(start);
  for (const dir of visited) {
    if (!dir.split(sep).includes("node_modules")) continue; // our own packages
    const pkg = manifest(dir);
    const author = typeof pkg.author === "string" ? pkg.author : (pkg.author?.name ?? "");
    const licence = typeof pkg.license === "string" ? pkg.license : "";
    components.push({ name: `${pkg.name} ${pkg.version}`, kind: "JavaScript package", licence, authors: author, files: licenceFiles(dir, 0), dir });
  }
}
components.sort((a, b) => (`${a.kind} ${a.name}` < `${b.kind} ${b.name}` ? -1 : 1));
const unknown = components.filter((c) => !c.licence && c.files.length === 0);
if (unknown.length > 0) fail(`no licence field and no licence file: ${unknown.map((c) => c.name).join(", ")}`);

// ---- Standard texts, for the components that ship no licence file of their own, and for the Rust standard library. ----
const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root }).toString().trim();
const standard = (id) => {
  const places = [join(sysroot, "share", "doc", "rust", "licenses", `${id}.txt`), join("/usr/share/common-licenses", id)];
  if (id === "Apache-2.0") places.unshift(join(root, "LICENSE"), join(root, "tools", "public-export", "overlay", "LICENSE"));
  const found = places.find((p) => existsSync(p));
  return found ? read(found) : null;
};
const texts = new Map(); // text -> the components it applies to
const add = (text, user) => {
  if (!texts.has(text)) texts.set(text, new Set());
  texts.get(text).add(user);
};
for (const c of components) for (const f of c.files) add(read(f), `${c.name} (${f.slice(c.dir.length + 1).replaceAll("\\", "/")})`);

const bare = components.filter((c) => c.files.length === 0);
const unresolved = [];
for (const c of bare) {
  // Of a choice ("A OR B") one licence is enough; take the first alternative whose standard text is here. All parts of "A AND B" apply.
  const alternatives = c.licence.replaceAll("/", " OR ").replace(/[()]/g, "").split(/\s+OR\s+/);
  const chosen = alternatives.map((a) => a.split(/\s+AND\s+/).map((part) => part.split(/\s+WITH\s+/)[0])).find((parts) => parts.every(standard));
  // No standard text here: the licence file of another component of the same authors under the same licence says the same thing.
  const donor = !chosen && c.authors ? components.find((d) => d.files.length > 0 && d.licence === c.licence && d.authors === c.authors) : null;
  if (donor) {
    for (const f of donor.files) add(read(f), `${c.name} (licence file of ${donor.name}, same authors and licence)`);
    continue;
  }
  if (!chosen) {
    unresolved.push(`${c.name} ("${c.licence}")`);
    continue;
  }
  for (const id of chosen) add(standard(id), `${c.name} (standard text of ${id})`);
}
if (unresolved.length > 0) fail(`no licence file and no standard text on this computer for: ${unresolved.join(", ")}`);
for (const id of ["MIT", "Apache-2.0"]) add(standard(id) ?? fail(`no standard text of ${id}`), "Rust standard library");

if (target.endsWith("windows-gnu")) {
  const runtime = "/usr/share/doc/mingw-w64-common/copyright";
  if (!existsSync(runtime)) fail(`${runtime} is missing: the Windows programs link the MinGW-w64 runtime`);
  add(read(runtime), "MinGW-w64 runtime (linked into the Windows programs)");
}

const rule = "=".repeat(100);
const lines = [
  "THIRD-PARTY NOTICES",
  "",
  "The programs in this package are built with the components listed below. Each stays under its own licence. Where a component offers",
  "a choice of licences, it is used under a permissive one (for example RocksDB under the Apache License 2.0). The list and the texts",
  `are generated at packaging time from the locked dependencies, for the target ${target}. Swanomaly's own licence is in the file LICENSE.`,
  "",
  rule,
  "COMPONENTS",
  rule,
  "Rust standard library: MIT OR Apache-2.0, the Rust project.",
  ...components.map((c) => `${c.name} [${c.kind}]: ${c.licence || "see its licence file"}${c.authors ? `, ${c.authors}` : ""}`),
  "",
  rule,
  "LICENCE AND NOTICE TEXTS",
  rule,
];
for (const [text, users] of [...texts].map(([t, u]) => [t, [...u].sort()]).sort((a, b) => (a[1][0] < b[1][0] ? -1 : 1))) {
  lines.push("", "-".repeat(100), "Applies to:", ...users.map((u) => `  ${u}`), "-".repeat(100), "", text);
}
mkdirSync(out, { recursive: true });
const licence = [join(root, "LICENSE"), join(root, "tools", "public-export", "overlay", "LICENSE")].find((p) => existsSync(p));
if (!licence) fail("the project's LICENSE file is missing");
copyFileSync(licence, join(out, "LICENSE"));
writeFileSync(join(out, "THIRD-PARTY-NOTICES.txt"), `${lines.join("\n")}\n`);
console.log(
  `notices for ${cargo}${npm ? ` and ${npm}` : ""} (${target}): ${components.length} components, ${bare.length} without a file of their own, ` +
    `${texts.size} texts, ${statSync(join(out, "THIRD-PARTY-NOTICES.txt")).size} bytes`,
);
