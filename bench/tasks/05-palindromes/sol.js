const input = require("fs").readFileSync(0, "utf8");
const lines = input.replace(/\n$/, "").split("\n");
const result = lines.map((line) => {
  const s = line.toLowerCase().replace(/[^a-z0-9]/g, "");
  return s === [...s].reverse().join("") ? "yes" : "no";
});
console.log(result.join("\n"));
