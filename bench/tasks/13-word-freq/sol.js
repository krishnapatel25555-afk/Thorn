const text = require("fs").readFileSync(0, "utf8");
const counts = new Map();
for (const word of text.match(/[A-Za-z]+/g) ?? []) {
  const key = word.toLowerCase();
  counts.set(key, (counts.get(key) ?? 0) + 1);
}
const top = [...counts]
  .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
  .slice(0, 10);
console.log(top.map(([word, count]) => `${word} ${count}`).join("\n"));
