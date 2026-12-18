// Writes the golden vectors of a table as "seedhex digesthex s" lines for the CUDA test harness.
//   node tools/gen-cuda-golden.cjs <golden.json> <out.txt>
const fs = require("fs");
const g = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
fs.mkdirSync(require("path").dirname(process.argv[3]), { recursive: true });
fs.writeFileSync(process.argv[3], g.vectors.map((v) => v.seed + " " + v.trace_digest + " " + v.s).join("\n") + "\n");
console.log(process.argv[3], g.vectors.length);
