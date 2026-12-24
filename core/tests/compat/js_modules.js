const fs = require("fs");
const src = fs.readFileSync(process.argv[2], "utf8");
const ely = new Function(src + "\nreturn __ely;")();
const out = {};
for (const [m, v] of Object.entries(ely)) {
  if (v && typeof v === "object" && !Array.isArray(v)) out[m] = Object.keys(v).filter((k) => typeof v[k] === "function").sort();
}
console.log(JSON.stringify(out));
