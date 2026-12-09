const input = require("fs").readFileSync(0, "utf8");
const lines = input.replace(/\n$/, "").split("\n");
const result = lines.map((line) =>
  line.replace(/(.)\1*/g, (run, ch) => ch + run.length),
);
console.log(result.join("\n"));
