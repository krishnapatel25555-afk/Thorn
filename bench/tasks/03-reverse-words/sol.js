const input = require("fs").readFileSync(0, "utf8");
const lines = input.replace(/\n$/, "").split("\n");
const result = lines.map((line) =>
  line.split(/\s+/).filter(Boolean).reverse().join(" "),
);
console.log(result.join("\n"));
